#!/usr/bin/env python3
"""Own a bounded reviewed source/receiver compiler container; no Hadoop/authentication run."""
import argparse
import datetime
import hashlib
import io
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
HARNESS = {'compile/cohort.json','compile/run_checks.py','compile/container_checks.py',
           'compile/README.md','compile/warning-allowance.json'}
MODULE_NAMES = {'parent-audit.json','controller.json','result.json','artifact-before.json',
                'artifact-after.json','java.security.jgss-prototype.jar','jdk.security.jgss-prototype.jar'}
RECEIVER_NAMES = {'source-freeze.json','cohort.json','parent-audit.json','controller.json',
                  'result.json','artifact-before.json','artifact-after.json','receiver.jar'}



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


def jar_entries(data):
    check(len(data) <= 1048576, 'bounded producer JAR required')
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        check(len(entries) <= 256 and len({x.filename for x in entries}) == len(entries)
              and all(x.file_size <= 1048576 for x in entries)
              and sum(x.file_size for x in entries) <= 8388608, 'bounded unique producer entries required')
        return {x.filename: sha(archive.read(x)) for x in entries if not x.is_dir()}


def validate_producers(contents, cohort):
    policy = json.loads(contents['compile/warning-allowance.json'])
    baseline = json.loads(contents['baseline/warning-allowance.json'])
    check(sha(contents['compile/warning-allowance.json']) == cohort['warningAllowanceSha256']
          and policy['warningCount'] == baseline['warningCount'] == 3
          and policy['automaticLearning'] is False and policy['lintSuppression'] is False
          and policy['baselinePolicySha256'] == sha(contents['baseline/warning-allowance.json'])
          and policy['originalStderr'] == baseline['allowedStderr']
          and sha(policy['originalStderr'].encode()) == policy['originalStderrSha256'],
          'exact original literal three-warning policy required')
    check(sha(contents[policy['originalSource']]) == policy['originalSourceSha256']
          and sha(contents[policy['modifiedSource']]) == policy['modifiedSourceSha256'],
          'source-bound diagnostic policy differs')
    original = contents[policy['originalSource']].decode().splitlines()
    modified = contents[policy['modifiedSource']].decode().splitlines()
    expected = policy['originalStderr']
    check(len(policy['locations']) == 3, 'exact reviewed diagnostic location map required')
    for item in policy['locations']:
        before, after = item['originalLine'], item['modifiedLine']
        check(original[before-1] == modified[after-1] == item['lineText']
              and original[before-2:before-1] == modified[after-2:after-1] == item['contextBefore']
              and original[before:before+1] == modified[after:after+1] == item['contextAfter'],
              'literal warning source/context changed')
        old = '/input/'+policy['originalSource']+':'+str(before)+': warning:'
        new = '/input/'+policy['modifiedSource']+':'+str(after)+': warning:'
        check(expected.count(old) == 1, 'ambiguous frozen diagnostic header')
        expected = expected.replace(old, new)
    check(expected == policy['modifiedStderr']
          and sha(expected.encode()) == policy['modifiedStderrSha256'], 'static literal mapped diagnostic differs')
    parent = json.loads(contents['modules/parent-audit.json'])
    controller = json.loads(contents['modules/controller.json'])
    result = json.loads(contents['modules/result.json'])
    check(parent['passed'] is True and parent['phase'] == 'metadata-build'
          and all(parent[k] is True for k in ('sameClassesAndJarsAsRunA',
              'sourceToolsArtifactsClassesBeforeAfterStable','ownedDockerWaitRemoveExplicitAbsence',
              'metadataCaseCompiledButNotExecuted'))
          and parent['source14']['source-changes.json'] == sha(contents['modules/source-changes.json']),
          'actual reviewed module producer differs')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(parent['receiptsSha256'][name] == sha(contents['modules/'+name]), 'module receipt identity differs')
    check(contents['modules/artifact-before.json'] == contents['modules/artifact-after.json']
          and controller['exitCode'] == 0 and controller['finalContainerState']['ExitCode'] == 0
          and controller['image']['Id'] == IMAGE
          and all(controller[k] is True for k in ('ownedCleanupSucceeded','ownedContainerAbsent',
              'sourceBeforeAfterEqual','privateDockerConfigRemoved'))
          and result['passed'] is True and result['artifactBeforeAfterEqual'] is True
          and result['metadataCaseCompiledButNotExecuted'] is True,
          'module compiler/stability/cleanup observations differ')
    check(all(result[k] is False for k in ('authenticationExecuted','credentialApiExecuted',
          'gssSaslExecuted','servicesStarted','dataNetworkTrafficExecuted')), 'module producer scope differs')
    for module, expected_jar in cohort['moduleJars'].items():
        data = contents['modules/'+module+'-prototype.jar']
        check(parent['jars'][module] == result['productionJars'][module] == expected_jar
              and sha(data) == expected_jar['sha256'] and jar_entries(data) == expected_jar['entries'],
              'exact paired module JAR differs')
    build = json.loads(contents['receiver/cohort.json'])
    freeze = json.loads(contents['receiver/source-freeze.json'])
    host = json.loads(contents['receiver/controller.json'])
    actual = json.loads(contents['receiver/result.json'])
    audit = json.loads(contents['receiver/parent-audit.json'])
    check(build['image'] == cohort['image'] == IMAGE and build['classpath'] == cohort['classpath']
          and build['jarsSha256'] == cohort['jarsSha256'] and build['toolsSha256'] == cohort['toolsSha256']
          and build['javaModulesSha256'] == cohort['javaModulesSha256']
          and build['javaReleaseSha256'] == cohort['javaReleaseSha256']
          and build['moduleJars'] == cohort['moduleJars'], 'receiver producer compiler/artifact cohort differs')
    check(audit['passed'] is True and host['passed'] is True and actual['passed'] is True
          and audit['sourceFreezeSha256'] == sha(contents['receiver/source-freeze.json'])
          and audit['cohortSha256'] == sha(contents['receiver/cohort.json'])
          and all(audit[k] is True for k in ('sourceBeforeAfterEqual','snapshotBeforeAfterEqual',
              'allOwnedCliChildrenWaited','privateDockerConfigRemoved','normalContainerExit',
              'ownedDockerWaitRemoveExplicitAbsence','sourceToolsJarsModulesBeforeAfterEqual',
              'allOwnedCompilerToolsWaited')), 'actual receiver producer postchecks differ')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(audit['receiptsSha256'][name] == sha(contents['receiver/'+name]), 'receiver receipt identity differs')
    source_map = {name: item['sha256'] for name,item in freeze['files'].items()}
    check(freeze['image'] == IMAGE and freeze['inputCount'] == len(source_map)
          and source_map == audit['sourceFiles']
          and source_map == {name:item['sha256'] for name,item in host['sourceBefore'].items()}
          and host['sourceBefore'] == host['sourceAfter']
          and contents['receiver/artifact-before.json'] == contents['receiver/artifact-after.json'],
          'receiver source/snapshot identities differ')
    check(source_map['compile/warning-allowance.json'] == sha(contents['baseline/warning-allowance.json'])
          and all(source_map[x['path']] == x['sha256'] for x in cohort['originalSourceEntries']),
          'receiver original/baseline provenance differs')
    check(all(actual[k] is True for k in ('originalControlSucceeded','ownedStrictCompilesSucceeded',
              'derivativeCompiled','twoIndependentOutputsEqual','sourceToolsJarsModulesBeforeAfterEqual',
              'allOwnedCompilerToolsWaited'))
          and all(actual[k] is False for k in ('hadoopBootstrapExecuted','classInitializationProbeExecuted',
              'authenticationExecuted','credentialOperationExecuted','dataNetworkTrafficExecuted','servicesStarted'))
          and all(item['actualWaitReturned'] and not item['killSent'] and item['exitCode'] == 0
              for item in actual['commands']), 'receiver compile-only outcome differs')
    data = contents['receiver/receiver.jar']
    expected_jar = cohort['receiverJar']
    check(audit['receiverJar'] == actual['receiverJar'] == expected_jar
          and len(data) == expected_jar['bytes'] and sha(data) == expected_jar['sha256']
          and jar_entries(data) == expected_jar['entries'], 'full original receiver artifact differs')
    check(set(cohort['removedReceiverClasses']) == {
        'org/apache/hadoop/hdfs/server/datanode/DataXceiver.class',
        'org/apache/hadoop/hdfs/protocol/datatransfer/Receiver.class',
        'org/apache/hadoop/hdfs/protocol/datatransfer/Receiver$1.class'}
          and all(name in expected_jar['entries'] for name in cohort['removedReceiverClasses']),
          'exact controlled receiver dependency exclusion differs')


def collect(root, module_root, receiver_root):
    cohort_bytes, _ = read_input(root/'compile/cohort.json')
    cohort = json.loads(cohort_bytes)
    check(cohort['image'] == IMAGE and set(cohort['moduleInputs']) == MODULE_NAMES
          and set(cohort['receiverInputs']) == RECEIVER_NAMES, 'exact image/producer sets required')
    repository = root.parents[3]
    paths = {name: root/relative(name) for name in HARNESS}
    expected = {}
    for name,item in cohort['repositoryInputs'].items():
        relative(name)
        check(name not in paths and not name.startswith(('normal/','compile/')), 'explicit source path collision')
        paths[name] = repository/relative(item['repositoryPath'])
        expected[name] = {k:item[k] for k in ('sha256','bytes','mode')}
    for prefix,directory,entries in (('modules/',module_root,cohort['moduleInputs']),
                                    ('receiver/',receiver_root,cohort['receiverInputs'])):
        for name,item in entries.items():
            relative(name)
            check('/' not in name and prefix+name not in paths, 'producer path collision')
            paths[prefix+name] = directory/name
            expected[prefix+name] = item
    actual_harness = {str(path.relative_to(root)) for path in (root/'compile').rglob('*') if path.is_file()}
    check(actual_harness == HARNESS
          and all(not path.is_symlink() for path in (root/'compile').rglob('*')), 'exact compiler source set required')
    contents,facts = {},{}
    for name,path in sorted(paths.items()):
        contents[name],facts[name] = read_input(path)
        if name in expected:
            check({k:facts[name][k] for k in ('sha256','bytes','mode')} == expected[name],
                  'frozen source/producer input differs')
    check(sum(item['bytes'] for item in facts.values()) <= 4194304-65536, 'bounded input plus manifest reservation')
    check(sha(contents['source-inventory.json']) == cohort['sourceInventorySha256'], 'new finite source inventory differs')
    for item in cohort['originalSourceEntries']:
        data = contents[item['path']]
        check(sha(data) == item['sha256'] and len(data) == item['bytes']
              and item['mode'] == '0o644' and item['upstreamGitMode'] == '100644'
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original six-source blob/mode identity differs')
    validate_producers(contents,cohort)
    return contents,facts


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
    parser.add_argument('--module-build-output', required=True, type=Path)
    parser.add_argument('--receiver-build-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker = args.docker_cli.resolve(strict=True)
    socket = args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local socket required')
    check(len(str(socket).encode()) <= 103 and not any(
        ord(char) < 32 or ord(char) == 127 or char in '%?#' for char in str(socket)), 'bounded local socket required')
    module_root, receiver_root = args.module_build_output, args.receiver_build_output
    check(all(path.is_absolute() and path.is_dir() and path.resolve() == path
              for path in (module_root, receiver_root)), 'explicit canonical module/receiver directories required')
    output = args.output
    check(output.is_absolute() and not output.exists() and not output.is_symlink()
          and output.parent.is_dir() and output.parent.resolve() == output.parent
          and not any(char in str(output) for char in ',\n\r'), 'fresh direct absolute output required')
    snapshot = output.with_name(output.name+'-input')
    config = output.with_name(output.name+'-docker-config')
    check(all(not path.exists() and not path.is_symlink() for path in (snapshot, config)),
          'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parents[1]
    contents, before = collect(root, module_root, receiver_root)
    output.mkdir(mode=0o700)
    name = 'prisena-dn-dual-compile-'+uuid.uuid4().hex[:12]
    label = 'org.prisena.datanode.dual.compile.owner'
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': str(output)}
    record = {'scope': 'six-original/real-joint/strict-owned compiler only; no class initialization/authentication/service',
        'startedAtUtc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'containerName': name, 'ownershipLabel': label, 'dockerCli': str(docker),
        'dockerCliSha256': binary_sha(docker), 'explicitDockerSocket': str(socket), 'dockerHost': host,
        'sourceRoot': str(root), 'sourceBefore': before, 'inputSnapshot': str(snapshot),
        'snapshotHasNoWritableMountAlias': True, 'mountWholeWorktree': False,
        'containerCommandDispatched': False, 'cliChildren': [], 'cleanup': [],
        'ownedCleanupSucceeded': False, 'ownedContainerAbsent': False,
        'privateDockerConfigRemoved': False, 'sourceBeforeAfterEqual': False,
        'snapshotBeforeAfterEqual': False, 'derivativeControlObserved': False,
        'passed': False, 'failureIsFeatureRed': False}
    config_identity = None
    attempted = False
    manifest = {name: {key: item[key] for key in ('sha256', 'bytes', 'mode')}
                for name, item in before.items()}
    source_freeze = {'schema': 'prisena-hdfs-dual-listener-compile-source-freeze-v1',
        'image': IMAGE, 'files': manifest, 'inputCount': len(manifest),
        'inputBytes': sum(item['bytes'] for item in manifest.values())}
    manifest_bytes = (json.dumps(source_freeze, indent=2)+'\n').encode()
    check(len(manifest_bytes) <= 65536, 'input manifest exceeds64KiB')

    def run(parts, seconds=20, ceiling=1048576):
        return command(cli+parts, environment, seconds, ceiling, record['cliChildren'])

    def snapshot_equal():
        paths = list(snapshot.rglob('*'))
        check(not any(path.is_symlink() for path in paths), 'snapshot symlink refused')
        actual = {str(path.relative_to(snapshot)) for path in paths if path.is_file()}
        return (actual == set(contents)|{'source-freeze.json'}
                and all(read_input(snapshot/name)[0] == data for name, data in contents.items())
                and read_input(snapshot/'source-freeze.json', 65536)[0] == manifest_bytes)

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
        (snapshot/'source-freeze.json').write_bytes(manifest_bytes)
        (snapshot/'source-freeze.json').chmod(0o644)
        check(snapshot_equal(), 'snapshot differs before dispatch')
        record['sourceFreezeSha256'] = sha(manifest_bytes)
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
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C.UTF-8', 'HOME=/tmp/receiver-compile-home',
            'PYTHONDONTWRITEBYTECODE=1', '/usr/bin/python3', '-I', '-B', '/input/compile/container_checks.py']
        _, current = collect(root, module_root, receiver_root)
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
              and compiler.get('derivativeCompiled') is True
              and compiler.get('allOwnedCompilerToolsWaited') is True
              and compiler.get('sourceToolsJarsModulesBeforeAfterEqual') is True,
              'receiver compile did not qualify; retain bounded actual prerequisite diagnostics')
        record['derivativeControlObserved'] = True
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
            _, after = collect(root, module_root, receiver_root)
            record['sourceAfter'] = after
            record['sourceBeforeAfterEqual'] = after == before
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
        except BaseException as error:
            record['postCheckFailure'] = type(error).__name__+': '+str(error)
        record['allOwnedCliChildrenWaited'] = all(
            not item['started'] or item['actualWaitReturned'] for item in record['cliChildren'])
        record['passed'] = bool(record['derivativeControlObserved'] and record.get('normalContainerExit') is True
            and record['ownedCleanupSucceeded'] and record['privateDockerConfigRemoved']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual']
            and record['allOwnedCliChildrenWaited'] and not any(item['killSent'] for item in record['cliChildren']))
        try:
            try:
                for name, data in (('source-freeze.json', manifest_bytes), ('cohort.json', contents['compile/cohort.json'])):
                    check(len(data) <= 1048576, 'bounded provenance output required')
                    (output/name).write_bytes(data)
                record['provenanceOutputsWritten'] = True
            except BaseException as error:
                record['passed'] = False
                record['provenanceOutputsWritten'] = False
                record['provenanceWriteFailure'] = type(error).__name__+': '+str(error)
            record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
            data = (json.dumps(record, indent=2)+'\n').encode()
            check(not any(path.is_symlink() for path in output.rglob('*')), 'output symlink refused')
            total = sum(path.stat().st_size for path in output.rglob('*') if path.is_file())
            check(len(data) <= 1048576 and total+len(data) <= 67108864, 'complete owned output exceeds64MiB')
            temporary = output/'controller.json.tmp'
            temporary.write_bytes(data)
            temporary.replace(output/'controller.json')
        except BaseException as error:
            # Storage/shape failures cannot promise durability; retain owned identity.
            record['passed'] = False
            record['receiptWriteFailure'] = type(error).__name__+': '+str(error)
            print(json.dumps({'receiptWriteFailure': type(error).__name__, 'ownedState': record}))
            raise
    parent = {'schema': 'prisena-hdfs-dual-listener-compile-parent-audit-v1',
        'scope': 'actual host postchecks of finite compile only; not independent review or runtime acceptance',
        'passed': False, 'sourceFiles': {name: item['sha256'] for name, item in before.items()},
        'sourceFreezeSha256': sha(manifest_bytes), 'cohortSha256': sha(contents['compile/cohort.json']),
        'receiptsSha256': {}, 'serverJars': {}, 'failureIsFeatureRed': False}
    for name in ('controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'):
        path = output/name
        if path.exists():
            data, _ = read_input(path)
            parent['receiptsSha256'][name] = sha(data)
    for key in ('sourceBeforeAfterEqual', 'snapshotBeforeAfterEqual', 'allOwnedCliChildrenWaited',
                'privateDockerConfigRemoved', 'normalContainerExit'):
        parent[key] = record.get(key) is True
    parent['ownedDockerWaitRemoveExplicitAbsence'] = bool(record['ownedCleanupSucceeded'] and record['ownedContainerAbsent'])
    compiler_path = output/'result.json'
    if compiler_path.is_file():
        compiler = json.loads(read_input(compiler_path)[0])
        parent['sourceToolsJarsModulesBeforeAfterEqual'] = compiler.get('sourceToolsJarsModulesBeforeAfterEqual') is True
        parent['allOwnedCompilerToolsWaited'] = compiler.get('allOwnedCompilerToolsWaited') is True
        if compiler.get('serverJars') is not None:
            check(set(compiler['serverJars']) == {'receiver-only.jar','dual-listener.jar'}, 'exact two output JARs required')
            for name,item in compiler['serverJars'].items():
                data, _ = read_input(output/name)
                check(sha(data) == item['sha256'] and len(data) == item['bytes']
                      and jar_entries(data) == item['entries'], 'actual server JAR differs from compiler receipt')
                parent['serverJars'][name] = item
    parent['passed'] = bool(record['passed'] and len(parent['receiptsSha256']) == 4
        and set(parent['serverJars']) == {'receiver-only.jar','dual-listener.jar'}
        and parent.get('sourceToolsJarsModulesBeforeAfterEqual') and parent.get('allOwnedCompilerToolsWaited')
        and binary_sha(output/'source-freeze.json') == parent['sourceFreezeSha256']
        and binary_sha(output/'cohort.json') == parent['cohortSha256'])
    parent_data = (json.dumps(parent, indent=2)+'\n').encode()
    check(len(parent_data) <= 1048576 and sum(path.stat().st_size for path in output.rglob('*') if path.is_file())
          + len(parent_data) <= 67108864, 'complete parent/owned output ceiling')
    (output/'parent-audit.json.tmp').write_bytes(parent_data)
    (output/'parent-audit.json.tmp').replace(output/'parent-audit.json')
    check(parent['passed'] == record['passed'], 'complete postcheck evidence unavailable')
    print(json.dumps({'output': str(output), 'passed': record['passed'],
                      'sourceStable': record['sourceBeforeAfterEqual'], 'cleanup': record['ownedCleanupSucceeded']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
