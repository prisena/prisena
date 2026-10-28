#!/usr/bin/env python3
"""Run one owned positive Docker HDFS/Rust integration cohort, with fixed public receipts."""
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
KINIT_SHA = '7fa197853379d66e817c0d4d0616d2734e82def61f9120ba24bac39c7f7687ab'
DOCKER_ENV = {'PATH': '/usr/bin:/bin', 'LANG': 'C'}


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
    parser.add_argument('--docker-cli', default='/Applications/Docker.app/Contents/Resources/bin/docker')
    parser.add_argument('--docker-socket', default='unix:///Users/xunixhuang/.docker/run/docker.sock')
    args = parser.parse_args()
    os.umask(0o077)
    repo = Path(__file__).resolve().parents[4]
    case = args.case.resolve()
    if case.parent != Path('/private/tmp') or not re.fullmatch('prisena-pure-rust-hdfs-case-[a-z0-9-]{1,40}', case.name):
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
    assert build['passed'] is True and build['ownedContainerAbsent'] is True
    assert build['sourceBefore'] == build['sourceAfter']
    assert manifest['rust-client'] == build['binary']
    for alias, expected in build['sourceAfter'].items():
        actual = fact(repo/'spikes/hdfs-pure-rust-client'/alias)
        assert all(actual[key] == expected[key] for key in ('bytes', 'sha256'))
    record = {'schema': 'prisena-pure-rust-hdfs-docker-parent-v1', 'passed': False,
        'failure': None, 'cleanupFailures': [], 'image': IMAGE, 'inputBefore': manifest,
        'clientElf': binary_elf, 'buildReceipt': fact(args.build_receipt),
        'outerSource': fact(Path(__file__)), 'ownedContainerAbsent': False,
        'actualDockerWaitExit': None, 'fixturePassed': False, 'applicationAcceptance': False}
    name = case.name
    label = 'prisena.hdfs.pure-rust.case=' + case.name
    base = [args.docker_cli, '--config', str(args.docker_config), '--host', args.docker_socket]
    cid = None
    def docker(arguments, timeout=30):
        result = subprocess.run(base + arguments, env=DOCKER_ENV, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
        if result.returncode or len(result.stdout) > 1048576 or len(result.stderr) > 65536:
            raise RuntimeError('docker-command-refused')
        return result.stdout
    try:
        image = json.loads(docker(['image', 'inspect', IMAGE]))[0]
        assert image['Id'] == IMAGE and image['Os'] == 'linux' and image['Architecture'] == 'arm64'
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
        inspected = json.loads(docker(['inspect', cid]))[0]
        assert inspected['Image'] == IMAGE
        assert inspected['Config']['Labels'].get('prisena.hdfs.pure-rust.case') == case.name
        host = inspected['HostConfig']
        assert host['NetworkMode'] == 'none' and host['ReadonlyRootfs'] is True
        assert not host.get('PortBindings') and host['Memory'] == 3221225472 and host['NanoCpus'] == 2000000000
        assert host['PidsLimit'] == 512 and host['CapDrop'] == ['ALL']
        record['dockerBefore'] = {'image': inspected['Image'], 'name': inspected['Name'],
            'network': host['NetworkMode'], 'readonlyRootfs': host['ReadonlyRootfs'],
            'memory': host['Memory'], 'nanoCpus': host['NanoCpus'], 'pidsLimit': host['PidsLimit'],
            'mounts': inspected['Mounts'], 'securityOpt': host['SecurityOpt']}
        docker(['start', cid])
        start = time.monotonic()
        record['actualDockerWaitExit'] = int(docker(['wait', cid], timeout=385).decode('ascii').strip())
        record['elapsedMillis'] = round((time.monotonic()-start)*1000)
        after = json.loads(docker(['inspect', cid]))[0]
        record['dockerStateAfterWait'] = after['State']
        assert after['State']['Running'] is False and after['State']['OOMKilled'] is False
        assert after['State']['ExitCode'] == record['actualDockerWaitExit']
        assert {p.name for p in output.iterdir()} == {'fixture-result.json'}
        receipt = output/'fixture-result.json'
        record['fixtureReceipt'] = fact(receipt)
        assert record['fixtureReceipt']['bytes'] <= 1048576
        fixture = json.loads(receipt.read_text())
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
        if cid is not None:
            try:
                inspected = json.loads(docker(['inspect', cid]))[0]
                assert inspected['Config']['Labels'].get('prisena.hdfs.pure-rust.case') == case.name
                if inspected['State']['Running']:
                    record['forcedOuterStop'] = True
                    docker(['stop', '--time', '10', cid])
                    record['passed'] = False
                record['cleanupDockerWaitExit'] = int(docker(['wait', cid]).decode('ascii').strip())
                docker(['rm', cid])
                record['ownedContainerAbsent'] = not docker(['ps', '-aq', '--filter', 'name=^/'+name+'$', '--filter', 'label='+label]).strip()
            except BaseException as error:
                record['cleanupFailures'].append(type(error).__name__)
        record['inputAfter'] = {alias: fact(snapshot/alias) for alias in manifest}
        record['sourceBeforeAfterEqual'] = record['inputAfter'] == manifest
        record['passed'] = bool(record['passed'] and record['ownedContainerAbsent']
            and record['sourceBeforeAfterEqual'] and not record['cleanupFailures'])
        (case/'parent-result.json').write_text(json.dumps(record, sort_keys=True, indent=2)+'\n')
    print(json.dumps({key: record.get(key) for key in ('passed', 'failure', 'actualDockerWaitExit',
        'fixturePassed', 'fixtureFailure', 'rustFailureCode', 'ownedContainerAbsent')}, sort_keys=True))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
