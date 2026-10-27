#!/usr/bin/env python3
"""One owned network-none exact-image compiler; explicit source-only metadata-build phase, never authentication."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import sys
import subprocess
import uuid

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
ALLOWED = {
    'README.md','source-inventory.json','prepare_source.py','source-changes.json',
    'controlled-source.patch','upstream/LICENSE','upstream/ADDITIONAL_LICENSE_INFO',
    'upstream/ASSEMBLY_EXCEPTION',
    'upstream/java.security.jgss/sun/security/jgss/krb5/Krb5Context.java',
    'upstream/jdk.security.jgss/com/sun/security/jgss/InquireType.java',
    'cohort.json','run_checks.py','container_checks.py','tests/MetadataPreconditions.java',
}



def stamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_state(root):
    actual = {str(path.relative_to(root)) for folder in ('upstream', 'tests')
              for path in (root / folder).rglob('*') if path.is_file()}
    expected = {name for name in ALLOWED if name.startswith(('upstream/', 'tests/'))}
    if actual != expected:
        raise RuntimeError('exact source/test path allowlist mismatch')
    result = {}
    for name in sorted(ALLOWED):
        path = root / name
        metadata = path.lstat()
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > 1048576:
            raise RuntimeError('bounded regular source required')
        for parent in path.parents:
            if parent == root:
                break
            if parent.is_symlink():
                raise RuntimeError('source parent symlink refused')
        result[name] = {'sha256': sha(path), 'bytes': metadata.st_size,
                        'mode': oct(stat.S_IMODE(metadata.st_mode)),
                        'device': metadata.st_dev, 'inode': metadata.st_ino,
                        'mtimeNs': metadata.st_mtime_ns}
    if sum(item['bytes'] for item in result.values()) > 4194304:
        raise RuntimeError('approved source input exceeds4MiB')
    return result


def explicitly_missing(result, name):
    expected = {f'Error response from daemon: No such container: {name}',
                f'Error: No such container: {name}', f'Error: No such object: {name}'}
    return (result.returncode == 1 and result.stdout.strip() in ('', '[]')
            and result.stderr.strip() in expected)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--docker-cli', required=True, type=Path)
    parser.add_argument('--docker-socket', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--phase',required=True,choices=['control-red','enum-green','metadata-build'])
    args = parser.parse_args()
    if not args.docker_cli.is_absolute() or not args.docker_socket.is_absolute():
        parser.error('explicit absolute local Docker CLI and Unix socket required')
    docker_path = args.docker_cli.resolve(strict=True)
    socket_path = args.docker_socket.resolve(strict=True)
    if not docker_path.is_file() or not os.access(docker_path, os.X_OK):
        parser.error('explicit executable regular Docker CLI required')
    if (not socket_path.is_socket() or len(str(socket_path).encode()) > 103
            or any(ord(c) < 32 or ord(c) == 127 for c in str(socket_path))
            or any(c in str(socket_path) for c in '%?#')):
        parser.error('existing explicit bounded local Unix socket required')
    host = 'unix://' + str(socket_path)
    root = Path(__file__).resolve().parent
    out = args.output
    if (not out.is_absolute() or out.exists() or not out.parent.is_dir()
            or out.parent.resolve() != out.parent or ',' in str(out)):
        parser.error('fresh absolute output under direct existing parent required')
    snapshot = out.parent / (out.name + '-input')
    if snapshot.exists():
        parser.error('fresh independent source snapshot path required')
    before = source_state(root)
    cohort = json.loads((root / 'cohort.json').read_text())
    if args.phase not in cohort.get('allowedBuildPhases', ['control-red','enum-green']):
        parser.error('phase not admitted by this exact source/compiler cohort; historical phase A requires its original source commit')
    out.mkdir(mode=0o700)
    config = out / 'docker-config'
    cli = [str(docker_path), '--config', str(config), '--host', host]
    environment = {'PATH': '/usr/local/bin:/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': str(out)}

    def run(parts, timeout=20):
        return subprocess.run(cli + parts, env=environment, capture_output=True,
                              text=True, timeout=timeout)

    name = 'prisena-jdk-metadata-build-' + uuid.uuid4().hex[:12]
    label = 'org.prisena.jdk.metadata-build.owner'
    record = {'scope': ('metadata-build original/metadata-derivative compiler/public-enum-resource probes; no provider/context/authentication'
                        if args.phase == 'metadata-build' else
                        'historical phase-A original/enum-only compiler/public-resource probes; no provider/context/authentication'),
              'phase':args.phase,
              'startedAtUtc': stamp(), 'containerName': name, 'ownershipLabel': label,
              'imageRequested': IMAGE, 'dockerHost': host, 'dockerCli': str(docker_path),
              'dockerCliSha256': sha(docker_path), 'explicitDockerSocket': str(socket_path),
              'sourceRoot': str(root), 'sourceBefore': before,
              'sourceSnapshotPath': str(snapshot), 'sourceSnapshotSha256': {},
              'sourceSnapshotOnlyApprovedFiles': True, 'mountWholeWorktree': False,
              'snapshotHasNoWritableMountAlias': True, 'commandArguments': None,
              'containerCommandDispatched': False, 'cleanup': [],
              'ownedCleanupSucceeded': False, 'ownedContainerAbsent': None,
              'sourceBeforeAfterEqual': False, 'privateDockerConfigRemoved': False}
    attempted = False
    try:
        snapshot.mkdir(mode=0o700)
        config.mkdir(mode=0o700)
        (config / 'config.json').write_text('{}\n')
        for input_name in before:
            target = snapshot / input_name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(root / input_name, target)
        hashes = {input_name: sha(snapshot / input_name) for input_name in before}
        if any(hashes[n] != before[n]['sha256'] for n in before):
            raise RuntimeError('source changed while snapshotting')
        record['sourceSnapshotSha256'] = hashes
        preparation = subprocess.run([sys.executable,str(snapshot/'prepare_source.py'),
            '--output',str(snapshot/'prepared')],env=environment,capture_output=True,text=True,timeout=20)
        record['hostPreparation']={'arguments':[str(Path(sys.executable).resolve()),
            str(snapshot/'prepare_source.py'),'--output',str(snapshot/'prepared')],
            'hostPythonSha256':sha(Path(sys.executable).resolve()),'exitCode':preparation.returncode,
            'stdoutSha256':hashlib.sha256(preparation.stdout.encode()).hexdigest(),
            'stderrSha256':hashlib.sha256(preparation.stderr.encode()).hexdigest()}
        if len(preparation.stdout.encode())>65536 or len(preparation.stderr.encode())>65536:
            raise RuntimeError('bounded source preparation diagnostics exceeded')
        (out/'preparation.stdout').write_text(preparation.stdout)
        (out/'preparation.stderr').write_text(preparation.stderr)
        if preparation.returncode:raise RuntimeError('exact source preparation failed')
        prepared={}
        for path in sorted((snapshot/'prepared').rglob('*')):
            if path.is_symlink():raise RuntimeError('prepared symlink refused')
            if path.is_file():
                metadata=path.stat()
                prepared[str(path.relative_to(snapshot))]={'sha256':sha(path),'bytes':metadata.st_size,
                    'mode':oct(stat.S_IMODE(metadata.st_mode))}
        declared=json.loads((snapshot/'source-changes.json').read_text())
        expected={'prepared/'+n for n in declared['preparedSourceFiles']}|{'prepared/preparation-manifest.json'}
        if set(prepared)!=expected:raise RuntimeError('exact prepared five-file allowlist differs')
        if sum(i['bytes'] for i in before.values())+sum(i['bytes'] for i in prepared.values())>4194304:
            raise RuntimeError('complete source snapshot exceeds4MiB')
        record['preparedSnapshot']=prepared
        checked = run(['image', 'inspect', IMAGE])
        if checked.returncode:
            raise RuntimeError('exact cached image unavailable; no pull')
        image = json.loads(checked.stdout)[0]
        if (image['Id'], image['Os'], image['Architecture']) != (IMAGE, 'linux', 'arm64'):
            raise RuntimeError('image cohort mismatch')
        record['image'] = {key: image.get(key) for key in ['Id', 'Os', 'Architecture', 'RepoDigests']}
        command = ['run', '--name', name, '--pull', 'never', '--label', label + '=' + name,
                   '--network', 'none', '--read-only', '--tmpfs', '/tmp:rw,nosuid,nodev,size=64m',
                   '--tmpfs','/work:rw,nosuid,nodev,size=60m',
                   '--memory', '768m', '--cpus', '2', '--pids-limit', '128',
                   '--log-driver', 'json-file', '--log-opt', 'max-size=1m', '--log-opt', 'max-file=1',
                   '--mount', 'type=bind,source=' + str(snapshot) + ',target=/input,readonly',
                   '--mount', 'type=bind,source=' + str(out) + ',target=/owned-output',
                   '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=5', '120',
                   '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C.UTF-8',
                   'HOME=/tmp/metadata-home', '/usr/bin/python3', '/input/container_checks.py',args.phase]
        record['commandArguments'] = command
        if (source_state(root) != before or any(sha(snapshot / n) != before[n]['sha256'] for n in before)
                or any(sha(snapshot/n)!=item['sha256'] for n,item in prepared.items())):
            raise RuntimeError('source or snapshot changed before dispatch')
        attempted = True
        record['containerCommandDispatched'] = True
        result = run(command, timeout=140)
        record.update(exitCode=result.returncode, stdout=result.stdout,
                      stderrBytes=len(result.stderr.encode()),
                      stderrSha256=hashlib.sha256(result.stderr.encode()).hexdigest())
        if len(result.stdout.encode())>65536 or len(result.stderr.encode())>65536:
            raise RuntimeError('bounded container controller output exceeded')
        (out / 'controller.stderr').write_text(result.stderr)
    except BaseException as error:
        record.update(failureType=type(error).__name__, failure=str(error))
    finally:
        if attempted:
            try:
                inspected = run(['container', 'inspect', name])
                record['cleanup'].append({'action': 'ownedInspect', 'exitCode': inspected.returncode,
                                          'stderr': inspected.stderr.strip()})
                if inspected.returncode != 0:
                    record['cleanupFailure'] = 'owned container not positively inspected'
                    record['explicitlyMissingWithoutOwnedInspect'] = explicitly_missing(inspected, name)
                else:
                    obj = json.loads(inspected.stdout)[0]
                    if obj['Config'].get('Labels', {}).get(label) != name:
                        record['cleanupFailure'] = 'ownership label mismatch; cleanup refused'
                    else:
                        record['finalContainerState'] = obj['State']
                        confirmed = True
                        if obj['State']['Running']:
                            stopped = run(['stop', '--timeout', '5', name])
                            record['cleanup'].append({'action': 'stop', 'exitCode': stopped.returncode,
                                                      'stderr': stopped.stderr.strip()})
                            confirmed &= stopped.returncode == 0
                        waited = run(['wait', name])
                        record['cleanup'].append({'action': 'wait', 'exitCode': waited.returncode,
                                                  'result': waited.stdout.strip(), 'stderr': waited.stderr.strip()})
                        confirmed &= waited.returncode == 0 and waited.stdout.strip().lstrip('-').isdigit()
                        removed = run(['rm', name])
                        record['cleanup'].append({'action': 'remove', 'exitCode': removed.returncode,
                                                  'stderr': removed.stderr.strip()})
                        confirmed &= removed.returncode == 0
                        absent = run(['container', 'inspect', name])
                        missing = explicitly_missing(absent, name)
                        record['absenceObservation'] = {'exitCode': absent.returncode,
                            'stdout': absent.stdout.strip(), 'stderr': absent.stderr.strip()}
                        record['cleanup'].append({'action': 'confirmAbsent', 'explicitNoSuchContainer': missing})
                        record['ownedContainerAbsent'] = missing and removed.returncode == 0
                        record['ownedCleanupSucceeded'] = confirmed and record['ownedContainerAbsent']
                        if not record['ownedCleanupSucceeded']:
                            record['cleanupFailure'] = 'stop/wait/remove/explicit absence not all confirmed'
            except BaseException as error:
                # Name, endpoint, dispatched command and uncertainty survive any cleanup exception.
                record['cleanupFailure'] = type(error).__name__ + ': ' + str(error)
                record['ownedCleanupSucceeded'] = False
        try:
            if config.exists():
                info = config.lstat()
                if not stat.S_ISDIR(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o700 or info.st_uid != os.getuid():
                    raise RuntimeError('private Docker config directory identity refused')
                settings = config / 'config.json'
                if settings.exists():
                    if settings.is_symlink() or not settings.is_file():
                        raise RuntimeError('private Docker config file shape refused')
                    settings.unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailure'] = type(error).__name__ + ': ' + str(error)
            record['privateDockerConfigRemoved'] = False
        try:
            record['sourceAfter'] = source_state(root)
            record['sourceBeforeAfterEqual'] = record['sourceAfter'] == before
        except BaseException as error:
            record['sourceAfterFailure'] = type(error).__name__ + ': ' + str(error)
            record['sourceBeforeAfterEqual'] = False
        record['finishedAtUtc'] = stamp()
        # Last independent step: earlier cleanup/inspection failures cannot skip this receipt.
        try:
            temporary_receipt = out / 'controller.json.tmp'
            data=(json.dumps(record,indent=2)+'\n').encode()
            if len(data)>1048576 or sum(q.stat().st_size for q in out.rglob('*') if q.is_file())+len(data)>67108864:
                raise RuntimeError('bounded controller/owned output exceeded')
            temporary_receipt.write_bytes(data)
            temporary_receipt.replace(out / 'controller.json')
        except BaseException as error:
            # Storage failure cannot promise durability; retain exact owned identity on stdout.
            print(json.dumps({'receiptWriteFailure': type(error).__name__, 'ownedState': record}))
            raise
    print(json.dumps({'output': str(out), 'exitCode': record.get('exitCode'),
                      'sourceStable': record['sourceBeforeAfterEqual'],
                      'cleanup': record['ownedCleanupSucceeded']}))
    if (record.get('exitCode') != 0 or not record['sourceBeforeAfterEqual']
            or not record['ownedCleanupSucceeded'] or not record['privateDockerConfigRemoved']):
        raise SystemExit(1)


if __name__ == '__main__':
    main()
