#!/usr/bin/env python3
"""Own one frozen normal RFC4752 fixture; credentials and tokens stay in tmpfs."""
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
FIXTURE_INPUTS = {'run_fixture.py', 'fixture.py', 'Rfc4752Positive.java', 'cohort.json', 'SOURCE.md'}
INPUT_LIMIT = 4194304
OUTPUT_LIMIT = 1048576
LABEL = 'org.prisena.jdk.rfc4752.normal.owner'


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


def collect(root, build_output, cohort):
    build = cohort['moduleBuild']
    check(build['status'] == 'bound' and cohort['phase'] == 'rfc4752-positive'
          and cohort['requiredMetadataCaseImplemented'] is True, 'RFC module artifacts must be bound')
    paths = {n: root/n for n in FIXTURE_INPUTS}
    core = root.parent
    check(len(cohort['borrowedInputs']) == 9, 'exact nine borrowed inputs required')
    for relative, item in cohort['borrowedInputs'].items():
        safe_relative(relative)
        source_name = item['repositoryRelativeToMetadataRoot']
        safe_relative(source_name)
        check(source_name.split('/')[0] in ('positive','green') and relative not in paths,
              'explicit bounded ordinary source path required')
        path = core/source_name
        _, fact = file_bytes(path, ceiling=524288)
        check((fact['sha256'],fact['bytes'],fact['mode']) ==
              (item['sha256'],item['bytes'],item['mode']), 'exact borrowed source or evidence differs')
        paths[relative] = path
    check(len(build['coreSource14']) == 14, 'exact14 module source bindings required')
    core_facts = {}
    for name, expected in build['coreSource14'].items():
        safe_relative(name)
        _, fact = file_bytes(core/name)
        check(fact['sha256'] == expected, 'current module source14 differs')
        core_facts[name] = fact
    source_fact = build['sourceChanges']
    check(source_fact['path'] == 'modules/source-changes.json', 'exact module source path required')
    paths[source_fact['path']] = core/'source-changes.json'
    check(build['parentReceipt']['path'] == 'modules/parent-audit.json', 'exact parent audit path required')
    paths[build['parentReceipt']['path']] = build_output/'parent-audit.json'
    check(set(build['receipts']) == {'controller.json','result.json','artifact-before.json','artifact-after.json'},
          'exact four compiler receipts required')
    for name, item in build['receipts'].items():
        check(item['path'] == 'modules/'+name, 'exact compiler receipt path required')
        paths[item['path']] = build_output/name
    check(set(build['moduleJars']) == {'java.security.jgss','jdk.security.jgss'}, 'two exact module JARs required')
    for module, item in build['moduleJars'].items():
        check(item['path'] == 'modules/'+module+'-prototype.jar', 'exact module JAR path required')
        paths[item['path']] = build_output/(module+'-prototype.jar')
    check(set(paths) == set(cohort['inputFiles']) and len(paths) == len(cohort['inputFiles']) == 22,
          'exact22 input snapshot paths required')
    contents, facts = {}, {}
    for name, path in sorted(paths.items()):
        contents[name], facts[name] = file_bytes(path, ceiling=524288)
    check(sum(v['bytes'] for v in facts.values()) <= INPUT_LIMIT-65536, 'snapshot byte budget exceeded')
    check(facts[source_fact['path']]['sha256'] == source_fact['sha256'], 'exact source-change identity differs')
    check(facts[build['parentReceipt']['path']]['sha256'] == build['parentReceipt']['sha256'], 'exact compiler audit differs')
    for item in build['receipts'].values():
        check(facts[item['path']]['sha256'] == item['sha256'], 'exact compiler receipt identity differs')
    check(facts['SOURCE.md']['sha256'] == cohort['sourceSpecSha256'], 'exact RFC protocol source note differs')
    additional_bytes = contents['additional-source.json']
    check(digest(additional_bytes) == cohort['additionalSourceInventorySha256'], 'additional public source inventory differs')
    additional = json.loads(additional_bytes)
    check(len(additional['files']) == 1 and additional['files'][0]['path'] == 'upstream/org/ietf/jgss/MessageProp.java',
          'exact extra public source required')
    for item in additional['files']:
        data = contents[item['path']]
        check(len(data) == item['bytes'] and digest(data) == item['sha256']
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'extra public source bytes/blob differ')
    changes = json.loads(contents[source_fact['path']])
    context = next(v for v in changes['files'] if v['modulePath'].startswith('java.security.jgss/'))
    check(changes['metadataCaseImplemented'] is True and changes['selectorImplemented'] is True
          and changes['originCommit'] == '20a272cada273ceeec432dc027ddb62a93304143'
          and changes['selectedPrototypeSelector'] == cohort['metadataSelector']
          and context['modifiedSha256'] == build['contextSourceSha256'], 'exact RFC provider source case differs')
    parent = json.loads(contents[build['parentReceipt']['path']])
    compiler = json.loads(contents[build['receipts']['controller.json']['path']])
    result = json.loads(contents[build['receipts']['result.json']['path']])
    check(parent['passed'] is True and parent['phase'] == 'metadata-build'
          and parent['source14'] == build['coreSource14']
          and parent['frozenInputsSha256'] == build['sourceFreezeSha256']
          and parent['receiptsSha256'] == {n:v['sha256'] for n,v in build['receipts'].items()}
          and parent['metadataCaseCompiledButNotExecuted'] is True
          and parent['successfulMetadataRuntimeBranchExecuted'] is False
          and parent['ownedDockerWaitRemoveExplicitAbsence'] is True, 'actual compile-only parent binding differs')
    check(compiler['sourceBefore'] == compiler['sourceAfter']
          and {n:v['sha256'] for n,v in compiler['sourceBefore'].items()} == build['coreSource14']
          and compiler['sourceBeforeAfterEqual'] is True and compiler['ownedCleanupSucceeded'] is True
          and compiler['ownedContainerAbsent'] is True and compiler['privateDockerConfigRemoved'] is True,
          'actual compiler source/retirement binding differs')
    check(result['passed'] is True and result['phase'] == 'metadata-build'
          and result['metadataCaseCompiledButNotExecuted'] is True
          and result['successfulMetadataRuntimeBranchExecuted'] is False
          and result['authenticationExecuted'] is False and result['credentialApiExecuted'] is False
          and result['artifactBeforeAfterEqual'] is True, 'actual compile-only result differs')
    jars = {}
    for module, expected in build['moduleJars'].items():
        name = expected['path']
        check(facts[name]['sha256'] == expected['sha256'], 'exact module JAR differs')
        with zipfile.ZipFile(paths[name]) as archive:
            infos = archive.infolist()
            check(len(infos) <= 48 and len({v.filename for v in infos}) == len(infos), 'bounded unique JAR entries required')
            entries = {}
            total = 0
            for info in infos:
                safe_relative(info.filename.rstrip('/'))
                if info.is_dir():
                    check(any(n.startswith(info.filename) for n in expected['entries']), 'unexpected JAR directory')
                    continue
                check(info.file_size <= 262144 and not stat.S_ISLNK(info.external_attr >> 16), 'JAR entry refused')
                total += info.file_size
                check(total <= 524288, 'JAR expansion ceiling exceeded')
                entries[info.filename] = digest(archive.read(info))
            check(entries == expected['entries'], 'exact source-bound JAR entries differ')
        jars[module] = {'sha256': expected['sha256'], 'entries': expected['entries']}
    check(jars == parent['jars'] == result['productionJars'], 'source-to-actual-module JAR binding differs')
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
    parser.add_argument('--module-build-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker, socket = args.docker_cli.resolve(strict=True), args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local Unix socket required')
    check(len(str(socket).encode()) <= 103 and not any(ord(v)<32 or ord(v)==127 or v in '%?#' for v in str(socket)),
          'bounded local socket path required')
    build_output = direct(args.module_build_output)
    check(build_output.is_dir(), 'existing explicit module-build output required')
    out = args.output
    check(out.is_absolute() and not out.exists() and not out.is_symlink() and out.parent.is_dir()
          and out.parent.resolve() == out.parent and not any(v in str(out) for v in ',\n\r'), 'fresh direct output path required')
    snapshot = out.with_name(out.name+'-input')
    config = out.with_name(out.name+'-docker-config')
    check(all(not p.exists() and not p.is_symlink() for p in (snapshot, config)), 'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parent
    cohort_bytes, _ = file_bytes(root/'cohort.json')
    cohort = json.loads(cohort_bytes)
    check(cohort['image'] == IMAGE, 'exact cached image required')
    contents, before, core_before = collect(root, build_output, cohort)
    out.mkdir(mode=0o700)
    name = 'prisena-jdk-rfc4752-positive-'+uuid.uuid4().hex[:12]
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH':'/usr/bin:/bin', 'LANG':'C', 'HOME':str(out)}
    record = {'scope':'one normal RFC4752 layer negotiation and confidential record; no HDFS or runtime adoption',
              'startedAtUtc':datetime.datetime.now(datetime.timezone.utc).isoformat(),
              'containerName':name, 'ownershipLabel':LABEL, 'dockerHost':host, 'dockerCli':str(docker),
              'dockerCliSha256':binary_sha(docker), 'explicitDockerSocket':str(socket),
              'hostPython':str(Path(sys.executable).resolve()), 'hostPythonSha256':binary_sha(Path(sys.executable).resolve()),
              'moduleBuildOutput':str(build_output), 'sourceBefore':before, 'coreBefore':core_before,
              'inputSnapshot':str(snapshot), 'containerCommandDispatched':False,
              'cleanup':[], 'ownedCleanupSucceeded':False, 'ownedContainerAbsent':False,
              'sourceBeforeAfterEqual':False, 'snapshotBeforeAfterEqual':False, 'privateDockerConfigRemoved':False,
              'expectedRfc4752PositiveObserved':False, 'stage':'snapshot'}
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
        return all(file_bytes(snapshot/n, ceiling=524288)[0] == data for n,data in contents.items()) and file_bytes(snapshot/'input-manifest.json', ceiling=65536)[0] == manifest_bytes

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
        _, current, core_current = collect(root, build_output, cohort)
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
        record['expectedRfc4752PositiveObserved'] = bool(result['exitCode'] == 0 and fixture.get('passed') is True
            and fixture.get('allOwnedChildrenWaited') is True and fixture.get('credentialStateRemoved') is True
            and fixture.get('publicConsumer',{}).get('healthyEstablished') is True
            and fixture.get('rfc4752Observed') is True
            and all(fixture.get('publicConsumer',{}).get(key) is True for key in
                ['metadataVerified','emptySaslResponseConsumed','layerNegotiated','selfAuthorized',
                 'controlPropertiesVerified','metadataAfterLayerVerified','messageVerified',
                 'applicationPropertiesVerified','postMessageMetadataVerified','cleanupReturned']))
        check(record['expectedRfc4752PositiveObserved'], 'normal RFC4752 metadata/negotiation/record not observed')
        record['stage'] = 'rfc4752-positive-observed'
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
            _, after, core_after = collect(root, build_output, cohort)
            record['sourceAfter'] = after
            record['coreAfter'] = core_after
            record['sourceBeforeAfterEqual'] = after == before and core_after == core_before
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
        except BaseException as error:
            record['postCheckFailureType'] = type(error).__name__
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        record['passed'] = bool(record['expectedRfc4752PositiveObserved'] and record.get('normalContainerExit') is True and record['ownedCleanupSucceeded']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual'] and record['privateDockerConfigRemoved'])
        record_bytes = (json.dumps(record,indent=2)+'\n').encode()
        existing_bytes = sum(p.stat().st_size for p in out.rglob('*') if p.is_file())
        check(len(record_bytes) <= 524288 and existing_bytes+len(record_bytes) <= OUTPUT_LIMIT, 'complete owned receipt exceeds1MiB')
        (out/'controller.json').write_bytes(record_bytes)
    print(json.dumps({'output':str(out),'expectedRfc4752PositiveObserved':record['expectedRfc4752PositiveObserved'],
                      'sourceStable':record['sourceBeforeAfterEqual'],'cleanup':record['ownedCleanupSucceeded'],'passed':record['passed']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
