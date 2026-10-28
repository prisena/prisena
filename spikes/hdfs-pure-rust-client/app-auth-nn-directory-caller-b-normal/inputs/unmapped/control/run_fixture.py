#!/usr/bin/env python3
"""Proposed owned normal cohort for the actual application authentication leaf."""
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
PROVIDER_INVENTORY_SHA = '2e8fcae49b2c8f9de53926e43eb10baa9005f60e22deacecdf481191857594ca'
ACCOUNT_SOURCE_SHA = 'a250f7e751b760432cf56347522130b779ea753958d9bd4358300646d15cb126'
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
    if not __debug__:
        raise RuntimeError('optimized-python-refused')
    parser = argparse.ArgumentParser()
    for name in ('case', 'binary', 'build-receipt', 'module-build', 'server-build', 'docker-config'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--docker-cli', type=Path, required=True)
    parser.add_argument('--docker-socket', type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    source = Path(__file__).resolve().parents[1]
    repo = args.repository.resolve(strict=True)
    case = args.case.resolve()
    if case.parent != Path('/private/tmp') or not re.fullmatch('prisena-app-auth-hdfs-case-[a-z0-9-]{1,40}', case.name):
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
    assert build['schema'] == 'prisena-app-auth-nn-directory-normal-client-portable-build-v1'
    assert build['passed'] is True and build['ownedContainerAbsent'] is True
    assert build['buildOnlyNoClientExecution'] is True and build['staticCrt'] is True
    assert build['network'] == 'none' and build['target'] == 'aarch64-unknown-linux-gnu'
    assert build['image'] == 'sha256:c1999f81da8e1f787006d58cbaece8ac4837d7ae04ad16784d829470f4bebc8d'
    assert build['actualDockerWaitExit'] == build['cleanupDockerWaitExit'] == 0
    assert build['containerPolicyVerified'] is True and not build['cleanupFailures']
    repository_before = source_facts(source)
    application_before = application_facts(repo, source)
    assert build['applicationInputsBefore'] == build['applicationInputsAfter'] == application_before
    assert build['sourceBefore'] == build['sourceAfter'] == repository_before
    assert build['repositorySourceBefore'] == build['repositorySourceAfter'] == repository_before
    assert manifest['rust-client'] == build['binary']
    record = {'schema': 'prisena-app-auth-nn-directory-normal-hdfs-docker-parent-v1', 'passed': False,
        'failure': None, 'cleanupFailures': [], 'image': IMAGE, 'inputBefore': manifest,
        'clientElf': binary_elf, 'buildReceipt': fact(args.build_receipt),
        'applicationInputsBefore': application_before,
        'outerSource': fact(Path(__file__)), 'repositorySourceBefore': repository_before,
        'repositorySourceBeforeAfterEqual': False, 'ownedContainerAbsent': False,
        'actualDockerWaitExit': None, 'fixturePassed': False, 'applicationAcceptance': False, 'sourceSelection': 'app-auth-nn-directory-normal-frozen-bundle'}
    name = case.name
    label = 'prisena.hdfs.app-auth-nn-directory-normal.case=' + case.name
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
        assert value['Config']['Labels'].get('prisena.hdfs.app-auth-nn-directory-normal.case') == case.name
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
        assert fixture['schema'] == 'prisena-app-auth-nn-directory-normal-hdfs-docker-runtime-v1'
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
            record['repositorySourceAfter'] = source_facts(source)
            record['repositorySourceBeforeAfterEqual'] = record['repositorySourceAfter'] == repository_before
            record['applicationInputsAfter'] = application_facts(repo, source)
            record['applicationInputsBeforeAfterEqual'] = record['applicationInputsAfter'] == application_before
        except BaseException as error:
            record['cleanupFailures'].append(type(error).__name__)
        record['passed'] = bool(record['passed'] and record['ownedContainerAbsent']
            and record.get('cleanupDockerWaitExit') == record['actualDockerWaitExit'] == 0
            and record['sourceBeforeAfterEqual'] and record['repositorySourceBeforeAfterEqual']
            and record.get('applicationInputsBeforeAfterEqual') is True
            and not record['cleanupFailures'])
        (case/'parent-result.json').write_text(json.dumps(record, sort_keys=True, indent=2)+'\n')
    print(json.dumps({key: record.get(key) for key in ('passed', 'failure', 'actualDockerWaitExit',
        'fixturePassed', 'fixtureFailure', 'rustFailureCode', 'ownedContainerAbsent')}, sort_keys=True))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
