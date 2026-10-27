#!/usr/bin/env python3
"""Own one static-metadata container; no Kerberos/Java executable is invoked."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import stat
import subprocess
import sys
import time
import uuid

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
INPUTS = {'run_tool_probe.py', 'tool_probe.py', 'tool-cohort.json'}
CEILING = 4194304


def stamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def digest(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(65536), b''):
            value.update(block)
    return value.hexdigest()


def sources(root):
    result = {}
    for name in sorted(INPUTS):
        path = root/name
        item = path.lstat()
        if not stat.S_ISREG(item.st_mode) or item.st_size > 131072:
            raise RuntimeError('bounded regular approved input required')
        result[name] = {'sha256': digest(path), 'bytes': item.st_size,
                        'mode': oct(stat.S_IMODE(item.st_mode)), 'inode': item.st_ino,
                        'device': item.st_dev, 'mtimeNs': item.st_mtime_ns}
    if sum(i['bytes'] for i in result.values()) > 262144:
        raise RuntimeError('three-file snapshot exceeds256KiB')
    return result


def bounded_command(arguments, environment, timeout, limit=1048576):
    process = subprocess.Popen(arguments, env=environment, stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    captured = {'stdout': bytearray(), 'stderr': bytearray()}
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ, 'stdout')
    selector.register(process.stderr, selectors.EVENT_READ, 'stderr')
    deadline = time.monotonic()+timeout
    try:
        while selector.get_map():
            if time.monotonic() >= deadline:
                raise RuntimeError('owned Docker CLI deadline exceeded')
            for key, _ in selector.select(timeout=min(0.1, max(0, deadline-time.monotonic()))):
                data = os.read(key.fileobj.fileno(), 16384)
                if not data:
                    selector.unregister(key.fileobj)
                else:
                    captured[key.data].extend(data)
                    if sum(len(v) for v in captured.values()) > limit:
                        raise RuntimeError('owned Docker CLI output ceiling exceeded')
        code = process.wait(timeout=max(0.01, deadline-time.monotonic()))
        return {'exitCode': code, **{k: bytes(v).decode('utf-8', errors='strict') for k,v in captured.items()}}
    finally:
        try:
            if process.poll() is None:
                process.kill()
        finally:
            process.wait(timeout=5)
            selector.close()
            process.stdout.close()
            process.stderr.close()


def explicitly_absent(result, name):
    allowed = {f'Error response from daemon: No such container: {name}',
               f'Error: No such container: {name}', f'Error: No such object: {name}'}
    return (result['exitCode'] == 1 and result['stdout'].strip() in ('', '[]')
            and result['stderr'].strip() in allowed)


def output_files(out):
    result = {}
    for path in sorted(out.rglob('*')):
        if path.is_symlink():
            raise RuntimeError('owned output symlink refused')
        if path.is_file():
            result[str(path.relative_to(out))] = {'bytes': path.stat().st_size, 'sha256': digest(path)}
    if sum(i['bytes'] for i in result.values()) > CEILING:
        raise RuntimeError('owned output exceeds4MiB')
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--docker-cli', type=Path, required=True)
    parser.add_argument('--docker-socket', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not args.docker_cli.is_absolute() or not args.docker_socket.is_absolute():
        parser.error('explicit absolute Docker executable and local Unix socket required')
    docker = args.docker_cli.resolve(strict=True)
    socket = args.docker_socket.resolve(strict=True)
    if not docker.is_file() or not os.access(docker, os.X_OK):
        parser.error('executable regular Docker CLI required')
    if (not socket.is_socket() or len(str(socket).encode()) > 103
            or any(ord(c)<32 or ord(c)==127 for c in str(socket))
            or any(c in str(socket) for c in '%?#')):
        parser.error('existing bounded explicit Unix socket required')
    out = args.output
    if (not out.is_absolute() or out.exists() or not out.parent.is_dir()
            or out.parent.resolve() != out.parent or ',' in str(out)):
        parser.error('fresh absolute output under direct existing parent required')
    snapshot = out.parent/(out.name+'-input')
    if snapshot.exists():
        parser.error('fresh independent private snapshot required')
    root = Path(__file__).resolve().parent
    before = sources(root)
    out.mkdir(mode=0o700)
    config = out/'docker-config'
    name = 'prisena-jdk-tool-metadata-'+uuid.uuid4().hex[:12]
    label = 'org.prisena.jdk.positive.tools.owner'
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    env = {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(out)}
    record = {'scope': 'tool/file/package/man metadata only; no Java/Kerberos/authentication/service calls',
              'startedAtUtc': stamp(), 'containerName': name, 'ownershipLabel': label,
              'dockerCli': str(docker), 'dockerCliSha256': digest(docker), 'dockerHost': host,
              'explicitDockerSocket': str(socket), 'hostPython': str(Path(sys.executable).resolve()),
              'hostPythonSha256': digest(Path(sys.executable).resolve()),
              'sourceBefore': before, 'inputSnapshot': str(snapshot), 'commandArguments': None,
              'containerCommandDispatched': False, 'ownedCleanupSucceeded': False,
              'ownedContainerAbsent': None, 'sourceBeforeAfterEqual': False,
              'privateDockerConfigRemoved': False, 'cleanup': []}
    attempted = False

    def run(parts, timeout=20, limit=1048576):
        return bounded_command(cli+parts, env, timeout, limit)

    try:
        snapshot.mkdir(mode=0o700)
        config.mkdir(mode=0o700)
        config_file = config/'config.json'
        config_file.write_text('{}\n')
        config_file.chmod(0o600)
        for source_name in INPUTS:
            shutil.copy2(root/source_name, snapshot/source_name)
        record['snapshotSha256'] = {n: digest(snapshot/n) for n in sorted(INPUTS)}
        if any(record['snapshotSha256'][n] != before[n]['sha256'] for n in INPUTS):
            raise RuntimeError('source changed while snapshotting')
        inspected = run(['image', 'inspect', IMAGE])
        if inspected['exitCode']:
            raise RuntimeError('exact cached image unavailable; no pull')
        image = json.loads(inspected['stdout'])[0]
        if (image['Id'],image['Os'],image['Architecture']) != (IMAGE,'linux','arm64'):
            raise RuntimeError('exact image/platform cohort differs')
        record['image'] = {k: image.get(k) for k in ('Id','Os','Architecture','RepoDigests')}
        command = ['run', '--name', name, '--pull', 'never', '--label', label+'='+name,
                   '--network', 'none', '--read-only', '--cap-drop', 'ALL',
                   '--security-opt', 'no-new-privileges',
                   '--tmpfs', '/tmp:rw,nosuid,nodev,noexec,size=8m',
                   '--memory', '384m', '--cpus', '1', '--pids-limit', '32',
                   '--log-driver', 'json-file', '--log-opt', 'max-size=64k', '--log-opt', 'max-file=1',
                   '--mount', 'type=bind,source='+str(snapshot)+',target=/input,readonly',
                   '--mount', 'type=bind,source='+str(out)+',target=/owned-output',
                   '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=5', '60',
                   '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C', 'PYTHONDONTWRITEBYTECODE=1',
                   'HOME=/tmp/tool-probe-home', '/usr/bin/python3', '-I', '-B', '/input/tool_probe.py']
        record['commandArguments'] = command
        if sources(root) != before or any(digest(snapshot/n) != before[n]['sha256'] for n in INPUTS):
            raise RuntimeError('approved source/snapshot changed before dispatch')
        attempted = True
        record['containerCommandDispatched'] = True
        result = run(command, timeout=80, limit=16384)
        record['containerResult'] = result
        actual = output_files(out)
        if set(actual) != {'docker-config/config.json','tool-metadata.json'}:
            raise RuntimeError('exact two-file pre-cleanup output allowlist differs')
        record['probeArtifact'] = actual['tool-metadata.json']
        metadata = json.loads((out/'tool-metadata.json').read_text())
        if (metadata.get('inputSha256') != record['snapshotSha256']
                or not metadata.get('passed') or result['exitCode'] != 0):
            raise RuntimeError('static tool metadata probe failed or input binding differs')
        record['probePassed'] = True
    except BaseException as error:
        record.update(failureType=type(error).__name__, failure=str(error))
    finally:
        if attempted:
            try:
                inspected = run(['container','inspect',name])
                record['cleanup'].append({'action':'ownedInspect', **inspected})
                if inspected['exitCode'] != 0:
                    raise RuntimeError('container not positively inspected; absence is not owned cleanup')
                obj = json.loads(inspected['stdout'])[0]
                # Inspect output is local metadata; only retain bounded ownership/state below.
                record['cleanup'][-1].pop('stdout')
                record['cleanup'][-1]['ownedLabel'] = obj['Config'].get('Labels',{}).get(label)
                if obj['Config'].get('Labels',{}).get(label) != name:
                    raise RuntimeError('ownership label mismatch; cleanup refused')
                record['finalContainerState'] = obj['State']
                success = True
                if obj['State']['Running']:
                    stopped = run(['stop','--timeout','5',name])
                    record['cleanup'].append({'action':'stop', **stopped})
                    success &= stopped['exitCode'] == 0
                waited = run(['wait',name])
                record['cleanup'].append({'action':'wait', **waited})
                success &= waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit()
                removed = run(['rm',name])
                record['cleanup'].append({'action':'remove', **removed})
                success &= removed['exitCode'] == 0
                absent = run(['container','inspect',name])
                missing = explicitly_absent(absent,name)
                record['cleanup'].append({'action':'confirmAbsent','explicitNoSuchContainer':missing,**absent})
                record['ownedContainerAbsent'] = removed['exitCode'] == 0 and missing
                record['ownedCleanupSucceeded'] = bool(success and record['ownedContainerAbsent'])
                if not record['ownedCleanupSucceeded']:
                    raise RuntimeError('stop/wait/remove/exact absence not all confirmed')
            except BaseException as error:
                record['cleanupFailure'] = type(error).__name__+': '+str(error)
        try:
            if config.exists():
                item = config.lstat()
                if not stat.S_ISDIR(item.st_mode) or stat.S_IMODE(item.st_mode) != 0o700 or item.st_uid != os.getuid():
                    raise RuntimeError('owned private config identity refused')
                settings = config/'config.json'
                if settings.is_symlink() or (settings.exists() and not settings.is_file()):
                    raise RuntimeError('owned config file shape refused')
                if settings.exists():
                    settings.unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailure'] = type(error).__name__+': '+str(error)
        try:
            record['sourceAfter'] = sources(root)
            record['sourceBeforeAfterEqual'] = record['sourceAfter'] == before
        except BaseException as error:
            record['sourceAfterFailure'] = type(error).__name__+': '+str(error)
        record['finishedAtUtc'] = stamp()
        try:
            record['outputBeforeReceipt'] = output_files(out)
            data = (json.dumps(record,indent=2)+'\n').encode()
            if len(data)>1048576 or sum(i['bytes'] for i in record['outputBeforeReceipt'].values())+len(data)>CEILING:
                raise RuntimeError('complete owned output exceeds4MiB')
            (out/'controller.json.tmp').write_bytes(data)
            (out/'controller.json.tmp').replace(out/'controller.json')
        except BaseException as error:
            print(json.dumps({'receiptWriteFailure':type(error).__name__,'ownedState':record}))
            raise
    print(json.dumps({'output':str(out),'probePassed':record.get('probePassed',False),
                      'sourceStable':record['sourceBeforeAfterEqual'],
                      'cleanup':record['ownedCleanupSucceeded']}))
    if (not record.get('probePassed') or not record['ownedCleanupSucceeded']
            or not record['sourceBeforeAfterEqual'] or not record['privateDockerConfigRemoved']):
        raise SystemExit(1)


if __name__ == '__main__':
    main()
