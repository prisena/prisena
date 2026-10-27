#!/usr/bin/env python3
"""Own a bounded original-source compiler container; no Hadoop/authentication run."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import selectors
import stat
import subprocess
import sys
import time
import uuid

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
HARNESS = {'source-inventory.json', 'pristine/cohort.json', 'pristine/run_checks.py',
           'pristine/container_checks.py', 'pristine/README.md'}


def check(value, message):
    if not value:
        raise RuntimeError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def binary_sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for data in iter(lambda: stream.read(65536), b''):
            value.update(data)
    return value.hexdigest()


def relative(name):
    path = Path(name)
    check(not path.is_absolute() and path.as_posix() == name and name not in ('', '.')
          and all(part not in ('.', '..') for part in path.parts), 'unsafe explicit input path')
    return path


def read_input(path, ceiling=1048576):
    check(all(not parent.is_symlink() for parent in path.parents), 'input parent symlink refused')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and stat.S_IMODE(before.st_mode) == 0o644
          and before.st_size <= ceiling, 'bounded regular0644 input required')
    with path.open('rb') as stream:
        data = stream.read(ceiling+1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode, item.st_size,
                             item.st_mtime_ns, item.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size,
          'input changed while reading')
    return data, {'sha256': sha(data), 'bytes': len(data), 'mode': '0o644',
                  'device': before.st_dev, 'inode': before.st_ino,
                  'mtimeNs': before.st_mtime_ns, 'ctimeNs': before.st_ctime_ns}


def collect(root):
    cohort_bytes, _ = read_input(root/'pristine/cohort.json')
    cohort = json.loads(cohort_bytes)
    inventory_bytes, _ = read_input(root/'source-inventory.json')
    check(cohort['image'] == IMAGE and sha(inventory_bytes) == cohort['sourceInventorySha256'],
          'exact image/source inventory required')
    inventory = json.loads(inventory_bytes)
    entries = inventory['files']
    check(len(entries) == inventory['fileCount'] == 30 and inventory['upstreamPatch'] is None,
          'exact thirty original sources required')
    expected = set(HARNESS)
    for item in entries:
        name = item['path']
        relative(name)
        check(name.startswith('upstream/') and name not in expected, 'source path collision')
        expected.add(name)
    actual = set()
    for folder in ('upstream', 'pristine'):
        for path in (root/folder).rglob('*'):
            check(not path.is_symlink(), 'source subtree symlink refused')
            if path.is_file():
                actual.add(str(path.relative_to(root)))
    check(actual == expected-{'source-inventory.json'}, 'exact owned source/harness path set differs')
    contents, facts = {}, {}
    for name in sorted(expected):
        contents[name], facts[name] = read_input(root/name)
    check(sum(item['bytes'] for item in facts.values()) <= 4194304-65536,
          'input snapshot exceeds4MiB with manifest reservation')
    for item in entries:
        data = contents[item['path']]
        check(facts[item['path']]['sha256'] == item['sha256'] and len(data) == item['bytes']
              and item['mode'] == '0o644' and item['upstreamGitMode'] == '100644'
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original source/blob/mode differs')
    return contents, facts


def command(arguments, environment, seconds, ceiling, owners):
    fact = {'arguments': arguments, 'seconds': seconds, 'started': False,
            'actualWaitReturned': False, 'killSent': False}
    owners.append(fact)
    selector = selectors.DefaultSelector()
    process = None
    data = {'stdout': bytearray(), 'stderr': bytearray()}
    deadline = time.monotonic()+seconds
    try:
        process = subprocess.Popen(arguments, env=environment, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        fact.update(started=True, pid=process.pid)
        selector.register(process.stdout, selectors.EVENT_READ, 'stdout')
        selector.register(process.stderr, selectors.EVENT_READ, 'stderr')
        while selector.get_map():
            check(time.monotonic() < deadline, 'owned Docker CLI deadline exceeded')
            for key, _ in selector.select(min(0.1, max(0, deadline-time.monotonic()))):
                block = os.read(key.fileobj.fileno(), 16384)
                if block:
                    data[key.data].extend(block)
                    check(sum(map(len, data.values())) <= ceiling, 'bounded Docker CLI output exceeded')
                else:
                    selector.unregister(key.fileobj)
        code = process.wait(timeout=max(0.01, deadline-time.monotonic()))
        fact.update(actualWaitReturned=True, exitCode=code)
        return {'exitCode': code, **{name: bytes(value).decode('utf-8', errors='strict')
                                    for name, value in data.items()}}
    finally:
        try:
            if process is not None:
                try:
                    if process.poll() is None:
                        fact['killSent'] = True
                        process.kill()
                finally:
                    fact.update(exitCode=process.wait(timeout=5), actualWaitReturned=True)
        finally:
            selector.close()
            if process is not None:
                process.stdout.close()
                process.stderr.close()
            for name, value in data.items():
                fact[name+'Bytes'] = len(value)
                fact[name+'Sha256'] = sha(value)


def absent(result, name):
    return result['exitCode'] == 1 and result['stdout'].strip() in ('', '[]') and result['stderr'].strip() in {
        'Error response from daemon: No such container: '+name,
        'Error: No such container: '+name, 'Error: No such object: '+name}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker-cli', required=True, type=Path)
    parser.add_argument('--docker-socket', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker = args.docker_cli.resolve(strict=True)
    socket = args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local socket required')
    check(len(str(socket).encode()) <= 103 and not any(
        ord(char) < 32 or ord(char) == 127 or char in '%?#' for char in str(socket)), 'bounded local socket required')
    output = args.output
    check(output.is_absolute() and not output.exists() and not output.is_symlink()
          and output.parent.is_dir() and output.parent.resolve() == output.parent
          and not any(char in str(output) for char in ',\n\r'), 'fresh direct absolute output required')
    snapshot = output.with_name(output.name+'-input')
    config = output.with_name(output.name+'-docker-config')
    check(all(not path.exists() and not path.is_symlink() for path in (snapshot, config)),
          'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parents[1]
    contents, before = collect(root)
    output.mkdir(mode=0o700)
    name = 'prisena-dn-pristine-'+uuid.uuid4().hex[:12]
    label = 'org.prisena.datanode.pristine.owner'
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': str(output)}
    record = {'scope': 'strict four-original-class pristine compiler only; no derivative/authentication/service',
        'startedAtUtc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'containerName': name, 'ownershipLabel': label, 'dockerCli': str(docker),
        'dockerCliSha256': binary_sha(docker), 'explicitDockerSocket': str(socket), 'dockerHost': host,
        'sourceRoot': str(root), 'sourceBefore': before, 'inputSnapshot': str(snapshot),
        'snapshotHasNoWritableMountAlias': True, 'mountWholeWorktree': False,
        'containerCommandDispatched': False, 'cliChildren': [], 'cleanup': [],
        'ownedCleanupSucceeded': False, 'ownedContainerAbsent': False,
        'privateDockerConfigRemoved': False, 'sourceBeforeAfterEqual': False,
        'snapshotBeforeAfterEqual': False, 'strictPristineControlObserved': False,
        'passed': False, 'failureIsFeatureRed': False}
    config_identity = None
    attempted = False
    manifest = {name: {key: item[key] for key in ('sha256', 'bytes', 'mode')}
                for name, item in before.items()}
    manifest_bytes = (json.dumps(manifest, indent=2)+'\n').encode()
    check(len(manifest_bytes) <= 65536, 'input manifest exceeds64KiB')

    def run(parts, seconds=20, ceiling=1048576):
        return command(cli+parts, environment, seconds, ceiling, record['cliChildren'])

    def snapshot_equal():
        paths = list(snapshot.rglob('*'))
        check(not any(path.is_symlink() for path in paths), 'snapshot symlink refused')
        actual = {str(path.relative_to(snapshot)) for path in paths if path.is_file()}
        return (actual == set(contents)|{'input-manifest.json'}
                and all(read_input(snapshot/name)[0] == data for name, data in contents.items())
                and read_input(snapshot/'input-manifest.json', 65536)[0] == manifest_bytes)

    try:
        snapshot.mkdir(mode=0o700)
        config.mkdir(mode=0o700)
        config_identity = config.stat()
        settings = config/'config.json'
        settings.write_bytes(b'{}\n')
        settings.chmod(0o600)
        for relative_name, data in contents.items():
            path = snapshot/relative_name
            path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            with path.open('xb') as stream:
                stream.write(data)
            path.chmod(0o644)
        (snapshot/'input-manifest.json').write_bytes(manifest_bytes)
        (snapshot/'input-manifest.json').chmod(0o644)
        check(snapshot_equal(), 'snapshot differs before dispatch')
        record['inputManifestSha256'] = sha(manifest_bytes)
        inspected = run(['image', 'inspect', IMAGE])
        check(inspected['exitCode'] == 0, 'exact cached image absent; no pull')
        image = json.loads(inspected['stdout'])[0]
        check((image['Id'], image['Os'], image['Architecture']) == (IMAGE, 'linux', 'arm64'), 'image/platform differs')
        record['image'] = {key: image.get(key) for key in ('Id', 'Os', 'Architecture', 'RepoDigests')}
        arguments = ['run', '--name', name, '--pull', 'never', '--label', label+'='+name,
            '--network', 'none', '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
            '--tmpfs', '/tmp:rw,nosuid,nodev,size=64m', '--tmpfs', '/work:rw,nosuid,nodev,size=60m',
            '--memory', '768m', '--cpus', '2', '--pids-limit', '96',
            '--log-driver', 'json-file', '--log-opt', 'max-size=1m', '--log-opt', 'max-file=1',
            '--mount', 'type=bind,source='+str(snapshot)+',target=/input,readonly',
            '--mount', 'type=bind,source='+str(output)+',target=/owned-output',
            '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=5', '180',
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C.UTF-8', 'HOME=/tmp/pristine-home',
            'PYTHONDONTWRITEBYTECODE=1', '/usr/bin/python3', '-I', '-B', '/input/pristine/container_checks.py']
        _, current = collect(root)
        check(current == before and snapshot_equal(), 'sources changed before dispatch')
        record['commandArguments'] = arguments
        attempted = True
        record['containerCommandDispatched'] = True
        result = run(arguments, seconds=200, ceiling=65536)
        record['containerResult'] = result
        result_path = output/'result.json'
        check(result_path.is_file() and not result_path.is_symlink() and result_path.stat().st_size <= 1048576,
              'bounded actual compiler receipt required')
        compiler = json.loads(result_path.read_bytes())
        record['compilerPassed'] = compiler.get('passed') is True
        record['compilerResultSha256'] = binary_sha(result_path)
        check(result['exitCode'] == 0 and compiler.get('passed') is True
              and compiler.get('pristineCompilerSucceeded') is True
              and compiler.get('allOwnedCompilerToolsWaited') is True
              and compiler.get('sourceToolsJarsLegalBeforeAfterEqual') is True,
              'strict pristine compile did not qualify; retain original diagnostic prerequisite')
        record['strictPristineControlObserved'] = True
    except BaseException as error:
        record['failureType'] = type(error).__name__
        record['failure'] = str(error)
    finally:
        if attempted:
            try:
                inspected = run(['container', 'inspect', name])
                check(inspected['exitCode'] == 0, 'positive owned-container inspect required')
                obj = json.loads(inspected['stdout'])[0]
                check(obj['Config'].get('Labels', {}).get(label) == name and obj['Image'] == IMAGE,
                      'owned container label/image differs')
                record['cleanup'].append({'action': 'ownedInspect', 'exitCode': 0})
                state = obj['State']
                record['finalContainerState'] = state
                record['normalContainerExit'] = bool(not state['Running'] and not state['OOMKilled']
                    and not state['Dead'] and state['ExitCode'] == 0 and state['Error'] == '')
                okay = True
                if state['Running']:
                    stopped = run(['stop', '--timeout', '5', name])
                    record['cleanup'].append({'action': 'stop', **stopped})
                    okay &= stopped['exitCode'] == 0
                waited = run(['wait', name])
                record['cleanup'].append({'action': 'wait', **waited})
                okay &= waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit()
                removed = run(['rm', name])
                record['cleanup'].append({'action': 'remove', **removed})
                okay &= removed['exitCode'] == 0
                missing = run(['container', 'inspect', name])
                exact_absence = absent(missing, name)
                record['cleanup'].append({'action': 'confirmAbsent', 'explicitNoSuchContainer': exact_absence, **missing})
                record['ownedContainerAbsent'] = removed['exitCode'] == 0 and exact_absence
                record['ownedCleanupSucceeded'] = bool(okay and record['ownedContainerAbsent'])
            except BaseException as error:
                record['cleanupFailure'] = type(error).__name__+': '+str(error)
        try:
            if config_identity is not None:
                info = config.lstat()
                check(stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o700
                      and info.st_uid == os.getuid()
                      and (info.st_dev, info.st_ino) == (config_identity.st_dev, config_identity.st_ino),
                      'owned Docker config identity changed')
                check({path.name for path in config.iterdir()} == {'config.json'}, 'Docker config children changed')
                settings = config/'config.json'
                check(not settings.is_symlink() and settings.is_file() and settings.read_bytes() == b'{}\n',
                      'private Docker config changed')
                settings.unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailure'] = type(error).__name__+': '+str(error)
        try:
            _, after = collect(root)
            record['sourceAfter'] = after
            record['sourceBeforeAfterEqual'] = after == before
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
        except BaseException as error:
            record['postCheckFailure'] = type(error).__name__+': '+str(error)
        record['allOwnedCliChildrenWaited'] = all(
            not item['started'] or item['actualWaitReturned'] for item in record['cliChildren'])
        record['passed'] = bool(record['strictPristineControlObserved'] and record.get('normalContainerExit') is True
            and record['ownedCleanupSucceeded'] and record['privateDockerConfigRemoved']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual']
            and record['allOwnedCliChildrenWaited'] and not any(item['killSent'] for item in record['cliChildren']))
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        try:
            data = (json.dumps(record, indent=2)+'\n').encode()
            check(not any(path.is_symlink() for path in output.rglob('*')), 'output symlink refused')
            total = sum(path.stat().st_size for path in output.rglob('*') if path.is_file())
            check(len(data) <= 1048576 and total+len(data) <= 67108864, 'complete owned output exceeds64MiB')
            temporary = output/'controller.json.tmp'
            temporary.write_bytes(data)
            temporary.replace(output/'controller.json')
        except BaseException as error:
            # Storage/shape failures cannot promise durability; retain owned identity.
            print(json.dumps({'receiptWriteFailure': type(error).__name__, 'ownedState': record}))
            raise
    print(json.dumps({'output': str(output), 'passed': record['passed'],
                      'sourceStable': record['sourceBeforeAfterEqual'], 'cleanup': record['ownedCleanupSucceeded']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
