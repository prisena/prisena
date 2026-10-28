#!/usr/bin/env python3
"""Run one owned checked-Host positive Docker cohort, with fixed public receipts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import time

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
PROVIDER_INVENTORY_SHA = '5a128c0594fb4c18f6bb3ac62e4d35125bb056b77c497fe2e616c7d681d53eab'
KINIT_SHA = '7fa197853379d66e817c0d4d0616d2734e82def61f9120ba24bac39c7f7687ab'
DOCKER_ENV = {'PATH': '/usr/bin:/bin', 'LANG': 'C'}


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
    """Bind repo-relative build inputs; provider tests remain opaque bytes only."""
    result = {}

    def admit(path, expected=None):
        check(path.is_relative_to(root), 'source-repository-bound')
        # Every ancestor must be an actual directory, not a symlink alias.
        parent = path.parent
        while parent != root:
            check(parent.is_dir() and not parent.is_symlink(), 'source-ancestor-directory')
            parent = parent.parent
        _, current = file_bytes(path, 16 * 1024 * 1024)
        if expected is not None:
            check(current == {'sha256': expected['sha256'], 'bytes': expected['bytes'],
                              'mode': oct(int(expected['mode'], 8))}, 'source-inventory-identity')
        alias = path.relative_to(root).as_posix()
        check(alias not in result, 'source-alias-duplicate')
        result[alias] = current

    for package, has_lock in (('checked-host', True), ('checked-mechanism', False)):
        base = root / 'spikes/hdfs-pure-rust-client' / package
        check(base.is_dir() and not base.is_symlink(), 'package-directory')
        admit(base / 'Cargo.toml')
        if has_lock:
            admit(base / 'Cargo.lock')
        source = base / 'src'
        check(source.is_dir() and not source.is_symlink(), 'source-directory')
        entries = list(source.rglob('*'))
        check(len(entries) <= 128 and all(not p.is_symlink() for p in entries), 'source-tree-bound')
        for path in sorted(p for p in entries if p.is_file()):
            check(path.suffix == '.rs', 'production-source-file-kind')
            admit(path)
    # The selected keytab package has no production build script or external
    # dependencies. Its cfg(test) module and fixture/oracle harnesses are not run.
    keytab = root / 'spikes/hdfs-credential-kernel/keytab'
    for name in ('Cargo.toml', 'Cargo.lock', 'src/lib.rs'):
        admit(keytab / name)
    docker = root / 'spikes/hdfs-pure-rust-client/checked-host/docker'
    for name in ('build_client.py', 'run_fixture.py', 'fixture.py'):
        admit(docker / name)

    provider = root / 'third_party/krb5'
    check(provider.is_dir() and not provider.is_symlink(), 'provider-directory')
    inventory_raw, inventory_fact = file_bytes(provider / 'source-inventory.json', 1024 * 1024, 0o644)
    check(inventory_fact['sha256'] == PROVIDER_INVENTORY_SHA, 'frozen-provider-inventory')
    inventory = json.loads(inventory_raw)
    check(inventory['schema'] == 'prisena-krb5-source-inventory-v1'
          and inventory['archive'] == {'bytes': 516135,
              'git': 'cfb5cae9561349eb4067015c60421977cfd066de',
              'sha256': '88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09',
              'version': '1.0.0'}, 'provider-archive-cohort')
    declared = {name: value['maintained'] for name, value in inventory['published'].items()}
    check(len(declared) == 143 and len(inventory['added']) == 20, 'complete-provider-inventory-count')
    check(not (set(declared) & set(inventory['added'])), 'provider-inventory-alias-duplicate')
    declared.update(inventory['added'])
    declared['checked-client.patch'] = inventory['patch']
    declared['source-inventory.json'] = {'sha256': PROVIDER_INVENTORY_SHA,
        'bytes': len(inventory_raw), 'mode': '0644'}
    entries = list(provider.rglob('*'))
    check(len(entries) <= 512 and all(not p.is_symlink() for p in entries), 'provider-source-tree-bound')
    files = {p.relative_to(provider).as_posix() for p in entries if p.is_file()}
    check(files == set(declared) and len(files) == 165, 'complete-provider-source-tree')
    for name in sorted(declared):
        path = Path(name)
        check(not path.is_absolute() and '..' not in path.parts, 'provider-inventory-path')
        admit(provider / path, declared[name])
    check(len(result) <= 256 and sum(v['bytes'] for v in result.values()) <= 8 * 1024 * 1024,
          'source-total-bound')
    return result


def fact(path):
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or path.is_symlink() or info.st_size > 16777216:
        raise RuntimeError('bounded-regular-input-required')
    raw = path.read_bytes()
    if len(raw) != info.st_size:
        raise RuntimeError('input-size-changed')
    return {'sha256': hashlib.sha256(raw).hexdigest(), 'bytes': len(raw),
            'mode': oct(stat.S_IMODE(info.st_mode))}


def elf(path):
    raw = path.read_bytes()
    if len(raw) > 16777216 or raw[:7] != b'\x7fELF\x02\x01\x01':
        raise RuntimeError('arm64-static-elf-required')
    machine = struct.unpack_from('<H', raw, 18)[0]
    phoff = struct.unpack_from('<Q', raw, 32)[0]
    entsize, count = struct.unpack_from('<HH', raw, 54)
    if machine != 183 or entsize != 56 or count > 64 or phoff + count * entsize > len(raw):
        raise RuntimeError('elf-program-header-bound')
    interpreter, needed = False, 0
    for index in range(count):
        kind, _, offset, _, _, size, _, _ = struct.unpack_from('<IIQQQQQQ', raw, phoff + index * entsize)
        if offset + size > len(raw):
            raise RuntimeError('elf-segment-bound')
        interpreter |= kind == 3
        if kind == 2:
            if size > 65536 or size % 16:
                raise RuntimeError('elf-dynamic-bound')
            for position in range(offset, offset + size, 16):
                tag, _ = struct.unpack_from('<QQ', raw, position)
                if tag == 0:
                    break
                needed += tag == 1
    if interpreter or needed:
        raise RuntimeError('dynamic-client-linkage-refused')
    return {'elfClass': 64, 'littleEndian': True, 'machine': machine,
            'hasInterpreter': interpreter, 'neededLibraries': needed}


def main():
    parser = argparse.ArgumentParser()
    for name in ('case', 'binary', 'build-receipt', 'module-build', 'server-build', 'docker-config'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--docker-cli', type=Path, required=True)
    parser.add_argument('--docker-socket', type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    repo = Path(__file__).resolve().parents[4]
    case = args.case.resolve()
    if case.parent != Path('/private/tmp') or not re.fullmatch('prisena-checked-host-hdfs-case-[a-z0-9-]{1,40}', case.name):
        raise RuntimeError('fresh-private-case-name-required')
    case.mkdir(mode=0o700)
    snapshot, output = case/'input', case/'output'
    snapshot.mkdir(mode=0o755)
    output.mkdir(mode=0o700)
    normal = repo/'spikes/hdfs-dn-coexistence/integration/dual-listener/normal'
    aliases = {'fixture.py': Path(__file__).with_name('fixture.py'),
        'normal-cohort.json': normal/'cohort.json', 'configuration.py': normal/'configuration.py',
        'reused/normal-helper.py': repo/'spikes/hdfs-jdk-metadata/positive/fixture.py',
        'oracle.parquet': repo/'test-data/prisena-demo.parquet', 'rust-client': args.binary}
    for name in ('NormalServiceControl', 'NormalNameNodeService', 'NormalDataNodeService'):
        alias = 'service-src/prisena/fixture/' + name + '.java'
        aliases[alias] = normal/alias
    module_names = ('parent-audit.json', 'controller.json', 'result.json', 'artifact-before.json',
                    'artifact-after.json', 'java.security.jgss-prototype.jar', 'jdk.security.jgss-prototype.jar')
    aliases['modules/source-changes.json'] = repo/'spikes/hdfs-jdk-metadata/source-changes.json'
    for name in module_names:
        aliases['modules/'+name] = args.module_build/name
    for name in ('source-freeze.json', 'cohort.json', 'parent-audit.json', 'controller.json', 'result.json',
                 'artifact-before.json', 'artifact-after.json', 'receiver-only.jar', 'dual-listener.jar'):
        aliases['server/'+name] = args.server_build/name
    assert len(aliases) == 26
    manifest = {}
    for alias, src in aliases.items():
        fact(src)
        dest = snapshot/alias
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
        dest.chmod(0o755 if alias == 'rust-client' else 0o644)
        manifest[alias] = fact(dest)
    assert sum(v['bytes'] for v in manifest.values()) <= 33554432
    (snapshot/'input-manifest.json').write_text(json.dumps(manifest, sort_keys=True, separators=(',', ':'))+'\n')
    (snapshot/'input-manifest.json').chmod(0o644)
    binary_elf = elf(snapshot/'rust-client')
    build = json.loads(args.build_receipt.read_text())
    assert build['schema'] == 'prisena-checked-host-client-portable-build-v1'
    assert build['passed'] is True and build['ownedContainerAbsent'] is True
    assert build['buildOnlyNoClientExecution'] is True and build['staticCrt'] is True
    assert build['network'] == 'none' and build['target'] == 'aarch64-unknown-linux-gnu'
    assert build['image'] == 'sha256:c1999f81da8e1f787006d58cbaece8ac4837d7ae04ad16784d829470f4bebc8d'
    assert build['actualDockerWaitExit'] == build['cleanupDockerWaitExit'] == 0
    assert build['containerPolicyVerified'] is True and not build['cleanupFailures']
    repository_before = source_facts(repo)
    assert build['sourceBefore'] == build['sourceAfter'] == repository_before
    assert build['repositorySourceBefore'] == build['repositorySourceAfter'] == repository_before
    assert manifest['rust-client'] == build['binary']
    record = {'schema': 'prisena-checked-host-hdfs-docker-parent-v1', 'passed': False,
        'failure': None, 'cleanupFailures': [], 'image': IMAGE, 'inputBefore': manifest,
        'clientElf': binary_elf, 'buildReceipt': fact(args.build_receipt),
        'outerSource': fact(Path(__file__)), 'repositorySourceBefore': repository_before,
        'repositorySourceBeforeAfterEqual': False, 'ownedContainerAbsent': False,
        'actualDockerWaitExit': None, 'fixturePassed': False, 'applicationAcceptance': False}
    name = case.name
    label = 'prisena.hdfs.checked-host.case=' + case.name
    base = [str(args.docker_cli), '--config', str(args.docker_config),
            '--host', 'unix://' + str(args.docker_socket)]
    cid = None
    create_attempted = False
    def docker(arguments, timeout=30):
        result = subprocess.run(base + arguments, env=DOCKER_ENV, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
        if result.returncode or len(result.stdout) > 1048576 or len(result.stderr) > 65536:
            raise RuntimeError('docker-command-refused')
        return result.stdout
    def owned_inspect(container):
        value = json.loads(docker(['inspect', container]))
        assert isinstance(value, list) and len(value) == 1
        value = value[0]
        assert value['Id'] == container and value['Name'] == '/' + name and value['Image'] == IMAGE
        assert value['Config']['Labels'].get('prisena.hdfs.checked-host.case') == case.name
        return value

    def owned_ids():
        ids = docker(['ps', '-aq', '--no-trunc', '--filter', 'name=^/' + name + '$',
                      '--filter', 'label=' + label]).decode('ascii').split()
        assert len(ids) <= 1 and all(re.fullmatch('[0-9a-f]{64}', item) for item in ids)
        return ids

    try:
        image = json.loads(docker(['image', 'inspect', IMAGE]))[0]
        assert image['Id'] == IMAGE and image['Os'] == 'linux' and image['Architecture'] == 'arm64'
        assert not owned_ids()
        create_attempted = True
        created = docker(['create', '--name', name, '--label', label, '--pull', 'never', '--network', 'none',
            '--read-only', '--user', '0:0', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
            '--memory', '3g', '--cpus', '2', '--pids-limit', '512', '--ulimit', 'fsize=16777216:16777216',
            '--tmpfs', '/state:rw,nosuid,nodev,noexec,size=402653184',
            '--tmpfs', '/tmp:rw,nosuid,nodev,size=134217728',
            '--mount', f'type=bind,src={snapshot},dst=/input,readonly',
            '--mount', f'type=bind,src={output},dst=/owned-output',
            '--entrypoint', '/usr/bin/timeout', IMAGE, '--signal=TERM', '--kill-after=10', '360',
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C',
            '/usr/bin/python3', '-I', '-B', '/input/fixture.py'])
        cid = created.decode('ascii').strip()
        assert re.fullmatch('[0-9a-f]{64}', cid)
        record['containerId'] = cid
        inspected = owned_inspect(cid)
        host = inspected['HostConfig']
        assert host['NetworkMode'] == 'none' and host['ReadonlyRootfs'] is True
        assert not host.get('PortBindings') and host['Memory'] == 3221225472 and host['NanoCpus'] == 2000000000
        assert host['PidsLimit'] == 512 and host['CapDrop'] == ['ALL']
        assert 'no-new-privileges' in host['SecurityOpt']
        assert host['Tmpfs'] == {'/state': 'rw,nosuid,nodev,noexec,size=402653184',
                                '/tmp': 'rw,nosuid,nodev,size=134217728'}
        assert any(item == {'Name': 'fsize', 'Soft': 16777216, 'Hard': 16777216}
                   for item in host['Ulimits'])
        assert len(inspected['Mounts']) == 2
        assert {(m['Destination'], m['Source'], m['RW']) for m in inspected['Mounts']
                if m['Type'] == 'bind'} == {('/input', str(snapshot), False),
                                           ('/owned-output', str(output), True)}
        assert inspected['Config']['User'] == '0:0'
        assert inspected['Config']['Entrypoint'] == ['/usr/bin/timeout']
        assert inspected['Config']['Cmd'] == ['--signal=TERM', '--kill-after=10', '360',
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C',
            '/usr/bin/python3', '-I', '-B', '/input/fixture.py']
        record['containerPolicyVerified'] = True
        record['dockerBefore'] = {'image': inspected['Image'], 'name': inspected['Name'],
            'network': host['NetworkMode'], 'readonlyRootfs': host['ReadonlyRootfs'],
            'memory': host['Memory'], 'nanoCpus': host['NanoCpus'], 'pidsLimit': host['PidsLimit'],
            'mounts': inspected['Mounts'], 'securityOpt': host['SecurityOpt']}
        docker(['start', cid])
        start = time.monotonic()
        waited = docker(['wait', cid], timeout=385).decode('ascii').strip()
        assert re.fullmatch('[0-9]{1,3}', waited)
        record['actualDockerWaitExit'] = int(waited)
        record['elapsedMillis'] = round((time.monotonic()-start)*1000)
        after = owned_inspect(cid)
        record['dockerStateAfterWait'] = after['State']
        assert after['State']['Running'] is False and after['State']['OOMKilled'] is False
        assert after['State']['ExitCode'] == record['actualDockerWaitExit']
        assert {p.name for p in output.iterdir()} == {'fixture-result.json'}
        receipt = output/'fixture-result.json'
        record['fixtureReceipt'] = fact(receipt)
        assert record['fixtureReceipt']['bytes'] <= 1048576
        fixture = json.loads(receipt.read_text())
        assert fixture['schema'] == 'prisena-checked-host-hdfs-docker-runtime-v1'
        assert fixture['applicationAcceptance'] is False and fixture['macosRuntimeAcceptance'] is False
        assert fixture['hostReaderBoundaryAcceptance'] is False
        record['fixturePassed'] = fixture['passed'] is True
        record['fixtureFailure'] = fixture['failure']
        record['rustFailureCode'] = fixture.get('rustFailureCode')
        kinit = fixture.get('runtimeBefore', {}).get('/usr/bin/kinit')
        if kinit is not None:
            assert kinit['sha256'] == KINIT_SHA and kinit['bytes'] == 67672 and kinit['resolved'] == '/usr/bin/kinit.mit'
        record['passed'] = record['fixturePassed'] and record['actualDockerWaitExit'] == 0
    except BaseException as error:
        record['failure'] = type(error).__name__
    finally:
        if create_attempted:
            try:
                ids = owned_ids()
                if ids:
                    owned = ids[0]
                    inspected = owned_inspect(owned)
                    if inspected['State']['Running']:
                        record['forcedOuterStop'] = True
                        docker(['stop', '--time', '10', owned])
                        record['passed'] = False
                    inspected = owned_inspect(owned)
                    if inspected['State']['Status'] != 'created':
                        waited = docker(['wait', owned]).decode('ascii').strip()
                        assert re.fullmatch('[0-9]{1,3}', waited)
                        record['cleanupDockerWaitExit'] = int(waited)
                    else:
                        record['ownedNeverStartedRemoved'] = True
                    docker(['rm', owned])
                record['ownedContainerAbsent'] = not owned_ids()
            except BaseException as error:
                record['cleanupFailures'].append(type(error).__name__)
        else:
            record['ownedContainerAbsent'] = True
        record['inputAfter'] = {alias: fact(snapshot/alias) for alias in manifest}
        record['sourceBeforeAfterEqual'] = record['inputAfter'] == manifest
        try:
            record['repositorySourceAfter'] = source_facts(repo)
            record['repositorySourceBeforeAfterEqual'] = record['repositorySourceAfter'] == repository_before
        except BaseException as error:
            record['cleanupFailures'].append(type(error).__name__)
        record['passed'] = bool(record['passed'] and record['ownedContainerAbsent']
            and record.get('cleanupDockerWaitExit') == record['actualDockerWaitExit'] == 0
            and record['sourceBeforeAfterEqual'] and record['repositorySourceBeforeAfterEqual']
            and not record['cleanupFailures'])
        (case/'parent-result.json').write_text(json.dumps(record, sort_keys=True, indent=2)+'\n')
    print(json.dumps({key: record.get(key) for key in ('passed', 'failure', 'actualDockerWaitExit',
        'fixturePassed', 'fixtureFailure', 'rustFailureCode', 'ownedContainerAbsent')}, sort_keys=True))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
