#!/usr/bin/env python3
"""Own one frozen healthy-context RED fixture; private credentials stay in tmpfs."""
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
import zipfile

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
FIXTURE_INPUTS = {'run_fixture.py', 'fixture.py', 'HealthyMetadataRed.java', 'fixture-cohort.json'}
INPUT_LIMIT = 4194304
OUTPUT_LIMIT = 1048576
LABEL = 'org.prisena.jdk.healthy.metadata.owner'


def check(condition, code):
    if not condition:
        raise RuntimeError(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def direct(path):
    check(path.is_absolute() and path.resolve(strict=True) == path, 'direct absolute input required')
    return path


def file_bytes(path, ceiling=262144, mode=0o644):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input parent symlink refused')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and stat.S_IMODE(before.st_mode) == mode,
          'regular input with exact selected mode required')
    check(before.st_size <= ceiling, 'input file byte ceiling')
    with path.open('rb') as stream:
        data = stream.read(ceiling+1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode, item.st_size,
                             item.st_mtime_ns, item.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size, 'input changed while reading')
    return data, {'sha256': digest(data), 'bytes': len(data), 'mode': oct(mode),
                  'device': before.st_dev, 'inode': before.st_ino, 'mtimeNs': before.st_mtime_ns}


def binary_sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(65536), b''):
            value.update(block)
    return value.hexdigest()


def safe_relative(name):
    path = Path(name)
    check(not path.is_absolute() and path.as_posix() == name and name not in ('', '.')
          and all(v not in ('..', '.') for v in path.parts), 'relative allowlist path refused')
    return path


def collect(root, phase_a, cohort):
    paths = {name: root/name for name in FIXTURE_INPUTS}
    inventory_bytes, inventory_fact = file_bytes(root/'source-inventory.json')
    check(inventory_fact['sha256'] == cohort['sourceInventorySha256'], 'source inventory identity differs')
    inventory = json.loads(inventory_bytes)
    entries = inventory['files']
    check(len(entries) == 110 and len({v['path'] for v in entries}) == 110, 'exact110 source inputs required')
    paths['source-inventory.json'] = root/'source-inventory.json'
    for item in entries:
        name = item['path']
        safe_relative(name)
        check(name not in paths and name.split('/')[0] in ('upstream', 'tool-source'), 'source allowlist collision')
        paths[name] = root/name
    check(set(cohort['fixtureInputs']) == FIXTURE_INPUTS, 'exact four fixture files required')
    core = root.parent
    check(len(cohort['phaseACoreInputs']) == 14, 'exact14 phase-A core inputs required')
    core_facts = {}
    for name, expected in cohort['phaseACoreInputs'].items():
        safe_relative(name)
        _, fact = file_bytes(core/name)
        check(fact['sha256'] == expected, 'current phase-A core source changed')
        core_facts[name] = fact
    paths['phase-a/source-changes.json'] = core/'source-changes.json'
    check(set(cohort['phaseAReceipts']) == {'controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'},
          'exact phase-A receipt set required')
    for name in cohort['phaseAReceipts']:
        paths['phase-a/'+name] = phase_a/name
    check(set(cohort['phaseAJars']) == {'java.security.jgss', 'jdk.security.jgss'}, 'two exact module JARs required')
    for module in cohort['phaseAJars']:
        paths['phase-a/'+module+'-prototype.jar'] = phase_a/(module+'-prototype.jar')
    contents, facts = {}, {}
    for name, path in sorted(paths.items()):
        contents[name], facts[name] = file_bytes(path)
    check(sum(v['bytes'] for v in facts.values()) <= INPUT_LIMIT-65536, 'snapshot budget exceeds reserved manifest bound')
    for item in entries:
        data, fact = contents[item['path']], facts[item['path']]
        check((fact['sha256'], fact['bytes'], fact['mode']) == (item['sha256'], item['bytes'], item['mode']),
              'inventoried source bytes or mode differ')
        if 'gitBlobSha1' in item:
            blob = hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
            check(blob == item['gitBlobSha1'], 'inventoried Git blob differs')
    for name, expected in cohort['phaseAReceipts'].items():
        check(facts['phase-a/'+name]['sha256'] == expected, 'parent phase-A receipt identity differs')
    changes = json.loads(contents['phase-a/source-changes.json'])
    check(cohort['phase'] == 'healthy-red' and cohort['metadataCaseImplemented'] is False
          and changes['metadataCaseImplemented'] is False and changes['selectorImplemented'] is True,
          'RED requires enum-only source with absent handler')
    parent = json.loads(contents['phase-a/controller.json'])
    result = json.loads(contents['phase-a/result.json'])
    check(parent.get('ownedCleanupSucceeded') is True and parent.get('ownedContainerAbsent') is True
          and parent.get('sourceBeforeAfterEqual') is True and parent.get('privateDockerConfigRemoved') is True
          and result.get('passed') is True and result.get('phase') == 'enum-green'
          and result.get('authenticationExecuted') is False and result.get('metadataCaseSuccessQualified') is False
          and result.get('artifactBeforeAfterEqual') is True, 'phase-A parent qualification differs')
    check({n:v['sha256'] for n,v in parent['sourceBefore'].items()} == cohort['phaseACoreInputs'],
          'phase-A parent source binding differs')
    check(result['productionJars'] == cohort['phaseAJars'], 'phase-A source-to-JAR receipt binding differs')
    for module, expected in cohort['phaseAJars'].items():
        name = 'phase-a/'+module+'-prototype.jar'
        check(facts[name]['sha256'] == expected['sha256'], 'phase-A JAR bytes differ')
        with zipfile.ZipFile(paths[name]) as archive:
            infos = archive.infolist()
            check(len(infos) <= 48 and len({v.filename for v in infos}) == len(infos), 'bounded unique JAR entries required')
            actual = {}
            total = 0
            for info in infos:
                safe_relative(info.filename.rstrip('/'))
                if info.is_dir():
                    check(any(n.startswith(info.filename) for n in expected['entries']), 'unexpected JAR directory')
                    continue
                check(info.file_size <= 262144 and not stat.S_ISLNK(info.external_attr >> 16), 'JAR entry refused')
                total += info.file_size
                check(total <= 524288, 'JAR expansion ceiling exceeded')
                actual[info.filename] = digest(archive.read(info))
            check(actual == expected['entries'], 'exact source-bound JAR entries differ')
    return contents, facts, core_facts


def bounded_command(arguments, environment, seconds, ceiling=1048576):
    selector = selectors.DefaultSelector()
    process = None
    captured = {'stdout': bytearray(), 'stderr': bytearray()}
    end = time.monotonic()+seconds
    try:
        process = subprocess.Popen(arguments, env=environment, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        selector.register(process.stdout, selectors.EVENT_READ, 'stdout')
        selector.register(process.stderr, selectors.EVENT_READ, 'stderr')
        while selector.get_map():
            check(time.monotonic() < end, 'owned Docker CLI deadline exceeded')
            for key, _ in selector.select(min(0.1, max(0, end-time.monotonic()))):
                data = os.read(key.fileobj.fileno(), 16384)
                if data:
                    captured[key.data].extend(data)
                    check(sum(map(len, captured.values())) <= ceiling, 'Docker CLI output ceiling exceeded')
                else:
                    selector.unregister(key.fileobj)
        code = process.wait(timeout=max(0.01, end-time.monotonic()))
        return {'exitCode': code, **{k:bytes(v).decode('utf-8', errors='strict') for k,v in captured.items()}}
    finally:
        try:
            if process is not None:
                try:
                    if process.poll() is None:
                        process.kill()
                finally:
                    process.wait(timeout=5)
        finally:
            selector.close()
            if process is not None:
                process.stdout.close()
                process.stderr.close()


def absent(result, name):
    return result['exitCode'] == 1 and result['stdout'].strip() in ('', '[]') and result['stderr'].strip() in {
        'Error response from daemon: No such container: '+name,
        'Error: No such container: '+name, 'Error: No such object: '+name}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker-cli', required=True, type=Path)
    parser.add_argument('--docker-socket', required=True, type=Path)
    parser.add_argument('--phase-a-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker, socket = args.docker_cli.resolve(strict=True), args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local Unix socket required')
    check(len(str(socket).encode()) <= 103 and not any(ord(v)<32 or ord(v)==127 or v in '%?#' for v in str(socket)),
          'bounded local socket path required')
    phase_a = direct(args.phase_a_output)
    check(phase_a.is_dir(), 'existing explicit phase-A output required')
    out = args.output
    check(out.is_absolute() and not out.exists() and not out.is_symlink() and out.parent.is_dir()
          and out.parent.resolve() == out.parent and not any(v in str(out) for v in ',\n\r'), 'fresh direct output path required')
    snapshot = out.with_name(out.name+'-input')
    config = out.with_name(out.name+'-docker-config')
    check(all(not p.exists() and not p.is_symlink() for p in (snapshot, config)), 'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parent
    cohort_bytes, _ = file_bytes(root/'fixture-cohort.json')
    cohort = json.loads(cohort_bytes)
    check(cohort['image'] == IMAGE, 'exact cached image required')
    contents, before, core_before = collect(root, phase_a, cohort)
    out.mkdir(mode=0o700)
    name = 'prisena-jdk-healthy-red-'+uuid.uuid4().hex[:12]
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH':'/usr/bin:/bin', 'LANG':'C', 'HOME':str(out)}
    record = {'scope':'healthy-context unsupported metadata RED only; no successful metadata/SASL/HDFS',
              'startedAtUtc':datetime.datetime.now(datetime.timezone.utc).isoformat(),
              'containerName':name, 'ownershipLabel':LABEL, 'dockerHost':host, 'dockerCli':str(docker),
              'dockerCliSha256':binary_sha(docker), 'explicitDockerSocket':str(socket),
              'hostPython':str(Path(sys.executable).resolve()), 'hostPythonSha256':binary_sha(Path(sys.executable).resolve()),
              'phaseAOutput':str(phase_a), 'sourceBefore':before, 'coreBefore':core_before,
              'inputSnapshot':str(snapshot), 'containerCommandDispatched':False,
              'cleanup':[], 'ownedCleanupSucceeded':False, 'ownedContainerAbsent':False,
              'sourceBeforeAfterEqual':False, 'snapshotBeforeAfterEqual':False, 'privateDockerConfigRemoved':False,
              'expectedHealthyMetadataRedObserved':False, 'stage':'snapshot'}
    attempted = False
    config_identity = None
    manifest = {n:{k:v[k] for k in ('sha256','bytes','mode')} for n,v in before.items()}
    manifest_bytes = (json.dumps(manifest, indent=2)+'\n').encode()
    check(len(manifest_bytes) <= 65536, 'snapshot manifest ceiling exceeded')

    def run(parts, seconds=20, ceiling=1048576):
        return bounded_command(cli+parts, environment, seconds, ceiling)

    def snapshot_equal():
        check(not any(p.is_symlink() for p in snapshot.rglob('*')), 'snapshot symlink refused')
        actual = {str(p.relative_to(snapshot)) for p in snapshot.rglob('*') if p.is_file()}
        if actual != set(manifest)|{'input-manifest.json'}:
            return False
        return all(file_bytes(snapshot/n)[0] == data for n,data in contents.items()) and file_bytes(snapshot/'input-manifest.json')[0] == manifest_bytes

    try:
        snapshot.mkdir(mode=0o700)
        config.mkdir(mode=0o700)
        config_identity = config.stat()
        settings = config/'config.json'
        settings.write_bytes(b'{}\n')
        settings.chmod(0o600)
        for relative, data in contents.items():
            target = snapshot/relative
            target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            with target.open('xb') as stream:
                stream.write(data)
            target.chmod(0o644)
        (snapshot/'input-manifest.json').write_bytes(manifest_bytes)
        (snapshot/'input-manifest.json').chmod(0o644)
        check(snapshot_equal(), 'snapshot identity differs before dispatch')
        record['snapshotManifestSha256'] = digest(manifest_bytes)
        record['stage'] = 'image-inspect'
        inspected = run(['image','inspect',IMAGE])
        check(inspected['exitCode'] == 0, 'exact cached image unavailable; no pull')
        image = json.loads(inspected['stdout'])[0]
        check((image['Id'],image['Os'],image['Architecture']) == (IMAGE,'linux','arm64'), 'exact image/platform differs')
        record['image'] = {k:image.get(k) for k in ('Id','Os','Architecture','RepoDigests')}
        command = ['run','--name',name,'--pull','never','--label',LABEL+'='+name,
                   '--network','none','--read-only','--cap-drop','ALL','--security-opt','no-new-privileges',
                   '--tmpfs','/state:rw,nosuid,nodev,noexec,size=32m',
                   '--tmpfs','/tmp:rw,nosuid,nodev,size=64m','--memory','768m','--cpus','2','--pids-limit','96',
                   '--log-driver','json-file','--log-opt','max-size=64k','--log-opt','max-file=1',
                   '--mount','type=bind,source='+str(snapshot)+',target=/input,readonly',
                   '--mount','type=bind,source='+str(out)+',target=/owned-output',
                   '--entrypoint','/usr/bin/timeout',IMAGE,'--kill-after=5','180',
                   '/usr/bin/env','-i','PATH=/usr/bin:/bin','LANG=C','HOME=/tmp/fixture-home',
                   'PYTHONDONTWRITEBYTECODE=1','/usr/bin/python3','-I','-B','/input/fixture.py']
        _, current, core_current = collect(root, phase_a, cohort)
        check(current == before and core_current == core_before and snapshot_equal(), 'inputs changed before dispatch')
        record['commandArguments'] = command
        attempted = True
        record['containerCommandDispatched'] = True
        record['stage'] = 'healthy-fixture'
        result = run(command, seconds=200, ceiling=16384)
        record['containerResult'] = result
        check(not any(p.is_symlink() for p in out.rglob('*')), 'output symlink refused')
        actual = {str(p.relative_to(out)) for p in out.rglob('*') if p.is_file()}
        check(actual == {'fixture-result.json'}, 'exact sanitized output file required')
        result_bytes, result_fact = file_bytes(out/'fixture-result.json', 524288, mode=0o600)
        fixture = json.loads(result_bytes)
        record['fixtureReceipt'] = result_fact
        record['fixturePassed'] = fixture.get('passed') is True
        record['expectedHealthyMetadataRedObserved'] = bool(result['exitCode'] == 0 and fixture.get('passed') is True
            and fixture.get('allOwnedChildrenWaited') is True and fixture.get('credentialStateRemoved') is True
            and fixture.get('publicConsumer',{}).get('healthyEstablished') is True
            and fixture.get('publicConsumer',{}).get('featureRed') is True)
        check(record['expectedHealthyMetadataRedObserved'], 'healthy missing-feature RED not observed')
        record['stage'] = 'expected-red-observed'
    except BaseException as error:
        record['failureType'] = type(error).__name__
        # Only controller's fixed checks reach failureCode; no native exception text.
        if type(error) is RuntimeError:
            record['failureCode'] = str(error)
    finally:
        if attempted:
            try:
                inspected = run(['container','inspect',name])
                check(inspected['exitCode'] == 0, 'positive owned-container inspection required')
                obj = json.loads(inspected['stdout'])[0]
                check(obj['Config'].get('Labels',{}).get(LABEL) == name and obj['Image'] == IMAGE,
                      'owned container label/image mismatch')
                record['cleanup'].append({'action':'ownedInspect','exitCode':0,'ownedLabel':name})
                record['finalContainerState'] = obj['State']
                state = obj['State']
                record['normalContainerExit'] = bool(not state['Running'] and not state['OOMKilled']
                    and not state['Dead'] and state['ExitCode'] == 0 and state['Error'] == '')
                okay = True
                if obj['State']['Running']:
                    stopped = run(['stop','--timeout','5',name])
                    record['cleanup'].append({'action':'stop',**stopped})
                    okay &= stopped['exitCode'] == 0
                waited = run(['wait',name])
                record['cleanup'].append({'action':'wait',**waited})
                okay &= waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit()
                removed = run(['rm',name])
                record['cleanup'].append({'action':'remove',**removed})
                okay &= removed['exitCode'] == 0
                missing = run(['container','inspect',name])
                exact_absence = absent(missing,name)
                record['cleanup'].append({'action':'confirmAbsent','explicitNoSuchContainer':exact_absence,**missing})
                record['ownedContainerAbsent'] = removed['exitCode'] == 0 and exact_absence
                record['ownedCleanupSucceeded'] = bool(okay and record['ownedContainerAbsent'])
            except BaseException as error:
                record['cleanupFailureType'] = type(error).__name__
                if type(error) is RuntimeError:
                    record['cleanupFailureCode'] = str(error)
        try:
            if config_identity is not None:
                item = config.lstat()
                check(stat.S_ISDIR(item.st_mode) and stat.S_IMODE(item.st_mode) == 0o700 and item.st_uid == os.getuid()
                      and (item.st_dev,item.st_ino) == (config_identity.st_dev,config_identity.st_ino), 'owned Docker config identity changed')
                check({p.name for p in config.iterdir()} == {'config.json'}, 'owned Docker config children changed')
                settings = config/'config.json'
                check(not settings.is_symlink() and settings.is_file() and settings.read_bytes() == b'{}\n', 'owned Docker config file changed')
                settings.unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailureType'] = type(error).__name__
        try:
            _, after, core_after = collect(root, phase_a, cohort)
            record['sourceAfter'] = after
            record['coreAfter'] = core_after
            record['sourceBeforeAfterEqual'] = after == before and core_after == core_before
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
        except BaseException as error:
            record['postCheckFailureType'] = type(error).__name__
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        record['passed'] = bool(record['expectedHealthyMetadataRedObserved'] and record.get('normalContainerExit') is True and record['ownedCleanupSucceeded']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual'] and record['privateDockerConfigRemoved'])
        record_bytes = (json.dumps(record,indent=2)+'\n').encode()
        existing_bytes = sum(p.stat().st_size for p in out.rglob('*') if p.is_file())
        check(len(record_bytes) <= 524288 and existing_bytes+len(record_bytes) <= OUTPUT_LIMIT, 'complete owned receipt exceeds1MiB')
        (out/'controller.json').write_bytes(record_bytes)
    print(json.dumps({'output':str(out),'expectedHealthyMetadataRedObserved':record['expectedHealthyMetadataRedObserved'],
                      'sourceStable':record['sourceBeforeAfterEqual'],'cleanup':record['ownedCleanupSucceeded'],'passed':record['passed']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
