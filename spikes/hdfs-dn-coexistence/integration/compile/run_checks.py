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
HARNESS = {'compile/cohort.json', 'compile/run_checks.py',
           'compile/container_checks.py', 'compile/README.md', 'compile/warning-allowance.json'}
MODULE_NAMES = {'parent-audit.json', 'controller.json', 'result.json', 'artifact-before.json',
                'artifact-after.json', 'java.security.jgss-prototype.jar', 'jdk.security.jgss-prototype.jar'}
STRICT_NAMES = {'controller.json', 'result.json', 'control-a-compile.stderr'}
PROBE_NAMES = {'controller.json', 'result.json', 'control-a-compile.stderr'}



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


def validate_producers(contents, cohort):
    allowance = json.loads(contents['compile/warning-allowance.json'])
    check(sha(contents['compile/warning-allowance.json']) == cohort['warningAllowanceSha256']
          and allowance['warningCount'] == 3 and allowance['initialStrictWarningCount'] == 2 and allowance['automaticLearning'] is False
          and allowance['lintSuppression'] is False, 'exact manual original diagnostic policy required')
    raw = contents['strict/control-a-compile.stderr']
    check(raw == allowance['strictStderr'].encode()
          and sha(raw) == allowance['strictStderrSha256']
          and raw.endswith(allowance['strictWerrorFooter'].encode())
          and allowance['initialAllowedStderr'].encode()
          == raw[:-len(allowance['strictWerrorFooter'].encode())] + b'2 warnings\n'
          and allowance['allowedStderr'].encode()
          == raw[:-len(allowance['strictWerrorFooter'].encode())]
              + allowance['lateFlowWarningBlock'].encode() + b'3 warnings\n'
          and sha(allowance['allowedStderr'].encode()) == allowance['allowedStderrSha256'],
          'strict raw prerequisite/manual warning blocks differ')
    check(sha(contents[allowance['source']]) == allowance['sourceSha256'],
          'warning-bearing original DataNode source differs')
    strict_host = json.loads(contents['strict/controller.json'])
    strict_result = json.loads(contents['strict/result.json'])
    check(strict_host['passed'] is False and strict_host['compilerPassed'] is False
          and strict_host['strictPristineControlObserved'] is False
          and strict_host['compilerResultSha256'] == sha(contents['strict/result.json'])
          and all(strict_host[key] is True for key in (
              'ownedCleanupSucceeded', 'ownedContainerAbsent', 'privateDockerConfigRemoved',
              'sourceBeforeAfterEqual', 'snapshotBeforeAfterEqual', 'allOwnedCliChildrenWaited'))
          and strict_host['sourceBefore'] == strict_host['sourceAfter'],
          'strict prerequisite host/source/cleanup observations differ')
    state = strict_host['finalContainerState']
    check(state['ExitCode'] == 1 and not state['Running'] and not state['OOMKilled']
          and not state['Dead'] and state['Error'] == '', 'strict prerequisite container outcome differs')
    check(strict_result['passed'] is False and strict_result['lastCompileExitCode'] == 1
          and strict_result['failureIsFeatureRed'] is False
          and strict_result['sourceToolsJarsLegalBeforeAfterEqual'] is True
          and strict_result['allOwnedCompilerToolsWaited'] is True
          and all(not item['killSent'] and item['actualWaitReturned'] for item in strict_result['commands']),
          'strict prerequisite is not the settled genuine compiler refusal')
    failed = [item for item in strict_result['commands'] if item['label'] == 'control-a-compile']
    check(len(failed) == 1 and failed[0]['exitCode'] == 1 and failed[0]['stdoutBytes'] == 0
          and failed[0]['stderrSha256'] == sha(raw), 'strict original diagnostic command differs')
    inventory = json.loads(contents['source-inventory.json'])
    for item in inventory['files']:
        check(strict_host['sourceBefore'][item['path']]['sha256'] == item['sha256'],
              'strict prerequisite did not observe this original source')
    probe_raw = contents['probe/control-a-compile.stderr']
    check(probe_raw == allowance['allowedStderr'].encode()
          and sha(probe_raw) == allowance['originalProbeStderrSha256']
          and sha(allowance['initialAllowedStderr'].encode()) == allowance['initialAllowedStderrSha256'],
          'full manually selected original probe diagnostic differs')
    probe_host = json.loads(contents['probe/controller.json'])
    probe_result = json.loads(contents['probe/result.json'])
    check(probe_host['passed'] is False and probe_host['compilerPassed'] is False
          and probe_host['derivativeControlObserved'] is False and probe_host['failureIsFeatureRed'] is False
          and probe_host['compilerResultSha256'] == sha(contents['probe/result.json'])
          and all(probe_host[key] is True for key in ('ownedCleanupSucceeded', 'ownedContainerAbsent',
              'privateDockerConfigRemoved', 'sourceBeforeAfterEqual', 'snapshotBeforeAfterEqual',
              'allOwnedCliChildrenWaited', 'provenanceOutputsWritten'))
          and probe_host['sourceBefore'] == probe_host['sourceAfter']
          and all(not item['killSent'] and item['actualWaitReturned'] for item in probe_host['cliChildren']),
          'original probe host/stability/cleanup observations differ')
    probe_state = probe_host['finalContainerState']
    check(probe_state['ExitCode'] == 1 and not probe_state['Running'] and not probe_state['OOMKilled']
          and not probe_state['Dead'] and probe_state['Error'] == ''
          and probe_host['image']['Id'] == IMAGE, 'original probe container policy-refusal outcome differs')
    check(probe_result['passed'] is False and probe_result['lastCompileExitCode'] == 0
          and probe_result['failureIsFeatureRed'] is False
          and probe_result['failure'] == 'exact compiler diagnostic policy refused; prerequisite failure, never feature RED'
          and probe_result['sourceToolsJarsModulesBeforeAfterEqual'] is True
          and probe_result['allOwnedCompilerToolsWaited'] is True
          and all(not item['killSent'] and item['actualWaitReturned'] for item in probe_result['commands'])
          and all(probe_result[key] is False for key in ('originalControlSucceeded',
              'ownedStrictCompilesSucceeded', 'derivativeCompiled', 'classInitializationProbeExecuted',
              'hadoopBootstrapExecuted', 'authenticationExecuted', 'credentialOperationExecuted', 'servicesStarted')),
          'original probe is not the settled complete javac diagnostic-policy refusal')
    probe_commands = [item for item in probe_result['commands'] if item['label'] == 'control-a-compile']
    probe_diagnostic = probe_result['diagnostics']['control-a']
    check(len(probe_commands) == 1 and probe_commands[0]['exitCode'] == 0
          and probe_commands[0]['stdoutBytes'] == 0 and probe_commands[0]['stderrSha256'] == sha(probe_raw)
          and probe_diagnostic['strictWarningsDenied'] is False
          and probe_diagnostic['exactManualOriginalAllowance'] is True
          and probe_diagnostic['fullDiagnosticMatchesFrozenPolicy'] is False
          and probe_diagnostic['actualSha256'] == sha(probe_raw)
          and probe_diagnostic['expectedSha256'] == allowance['initialAllowedStderrSha256'],
          'actual original javac/policy diagnostic observations differ')
    check(len(probe_result['lastCompileArtifacts']) == 15
          and sorted(probe_result['lastCompileArtifacts']) == cohort['originalProbeStockClassNames'],
          'complete original probe class name set differs')
    for source_name, expected_sha in cohort['originalProbeCompilerSourcesSha256'].items():
        check(probe_host['sourceBefore'][source_name]['sha256'] == expected_sha,
              'original probe compiler/policy source identity differs')
    check(cohort['originalProbeCompilerSourcesSha256']['compile/warning-allowance.json']
          == allowance['initialAllowanceSha256'], 'initial two-warning allowance identity differs')
    for source_name, item in cohort['repositoryInputs'].items():
        check(probe_host['sourceBefore'][source_name]['sha256'] == item['sha256'],
              'original probe did not observe this unchanged original/owned/derivative source')
    parent = json.loads(contents['modules/parent-audit.json'])
    controller = json.loads(contents['modules/controller.json'])
    result = json.loads(contents['modules/result.json'])
    check(parent['passed'] is True and parent['phase'] == 'metadata-build'
          and all(parent[key] is True for key in ('sameClassesAndJarsAsRunA',
              'sourceToolsArtifactsClassesBeforeAfterStable', 'ownedDockerWaitRemoveExplicitAbsence',
              'metadataCaseCompiledButNotExecuted'))
          and parent['source14']['source-changes.json'] == sha(contents['modules/source-changes.json'])
          and sha(contents['modules/source-changes.json']) == cohort['moduleSourceChangesSha256'],
          'reviewed module B parent/source identity differs')
    for name in ('controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'):
        check(parent['receiptsSha256'][name] == sha(contents['modules/'+name]),
              'module producer receipt differs')
    check(contents['modules/artifact-before.json'] == contents['modules/artifact-after.json']
          and controller['exitCode'] == 0 and controller['finalContainerState']['ExitCode'] == 0
          and all(controller[key] is True for key in ('ownedCleanupSucceeded', 'ownedContainerAbsent',
              'sourceBeforeAfterEqual', 'privateDockerConfigRemoved'))
          and controller['image']['Id'] == IMAGE and result['passed'] is True
          and result['artifactBeforeAfterEqual'] is True and result['metadataCaseCompiledButNotExecuted'] is True,
          'reviewed module B compiler/stability/cleanup observations differ')
    check(all(result[key] is False for key in ('authenticationExecuted', 'credentialApiExecuted',
          'gssSaslExecuted', 'servicesStarted', 'dataNetworkTrafficExecuted')),
          'module producer scope differs')
    for module, expected in cohort['moduleJars'].items():
        name = 'modules/'+module+'-prototype.jar'
        check(parent['jars'][module] == expected and result['productionJars'][module] == expected
              and sha(contents[name]) == expected['sha256'], 'paired module artifact identity differs')
        with zipfile.ZipFile(io.BytesIO(contents[name])) as archive:
            entries = archive.infolist()
            check(len(entries) <= 16 and len({entry.filename for entry in entries}) == len(entries)
                  and all(entry.file_size <= 1048576 for entry in entries), 'bounded exact module entries required')
            actual = {entry.filename: sha(archive.read(entry)) for entry in entries if not entry.is_dir()}
            check(actual == expected['entries'], 'paired module class/manifest entries differ')


def collect(root, module_root, strict_root, probe_root):
    cohort_bytes, _ = read_input(root/'compile/cohort.json')
    cohort = json.loads(cohort_bytes)
    check(cohort['image'] == IMAGE and set(cohort['moduleInputs']) == MODULE_NAMES
          and set(cohort['strictInputs']) == STRICT_NAMES
          and set(cohort['originalProbeInputs']) == PROBE_NAMES, 'exact image/external input set required')
    repository = root.parents[2]
    paths = {name: root/relative(name) for name in HARNESS}
    expected_facts = {}
    for name, item in cohort['repositoryInputs'].items():
        relative(name)
        check(name not in paths, 'repository source collision')
        paths[name] = repository/relative(item['repositoryPath'])
        expected_facts[name] = {key: item[key] for key in ('sha256', 'bytes', 'mode')}
    for prefix, directory, entries in (
            ('modules/', module_root, cohort['moduleInputs']), ('strict/', strict_root, cohort['strictInputs']),
            ('probe/', probe_root, cohort['originalProbeInputs'])):
        for name, item in entries.items():
            relative(name)
            check('/' not in name and prefix+name not in paths, 'external input collision')
            paths[prefix+name] = directory/name
            expected_facts[prefix+name] = item
    actual_harness = {str(path.relative_to(root)) for path in (root/'compile').rglob('*') if path.is_file()}
    check(actual_harness == HARNESS and all(not path.is_symlink() for path in (root/'compile').rglob('*')),
          'exact owned compile harness files required')
    contents, facts = {}, {}
    for name in sorted(paths):
        contents[name], facts[name] = read_input(paths[name])
        if name in expected_facts:
            check({key: facts[name][key] for key in ('sha256', 'bytes', 'mode')} == expected_facts[name],
                  'frozen repository/module/strict input identity differs')
    check(sum(item['bytes'] for item in facts.values()) <= 4194304-65536,
          'input snapshot exceeds4MiB with manifest reservation')
    inventory = json.loads(contents['source-inventory.json'])
    check(sha(contents['source-inventory.json']) == cohort['sourceInventorySha256']
          and len(inventory['files']) == inventory['fileCount'] == 30
          and inventory['upstreamPatch'] is None, 'exact thirty original sources required')
    for item in inventory['files']:
        data = contents[item['path']]
        check(sha(data) == item['sha256'] and len(data) == item['bytes']
              and item['mode'] == '0o644' and item['upstreamGitMode'] == '100644'
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original source/blob/mode differs')
    validate_producers(contents, cohort)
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
    parser.add_argument('--module-build-output', required=True, type=Path)
    parser.add_argument('--pristine-strict-output', required=True, type=Path)
    parser.add_argument('--original-probe-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker = args.docker_cli.resolve(strict=True)
    socket = args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local socket required')
    check(len(str(socket).encode()) <= 103 and not any(
        ord(char) < 32 or ord(char) == 127 or char in '%?#' for char in str(socket)), 'bounded local socket required')
    module_root, strict_root, probe_root = args.module_build_output, args.pristine_strict_output, args.original_probe_output
    check(all(path.is_absolute() and path.is_dir() and path.resolve() == path
              for path in (module_root, strict_root, probe_root)), 'explicit canonical module/strict/probe directories required')
    output = args.output
    check(output.is_absolute() and not output.exists() and not output.is_symlink()
          and output.parent.is_dir() and output.parent.resolve() == output.parent
          and not any(char in str(output) for char in ',\n\r'), 'fresh direct absolute output required')
    snapshot = output.with_name(output.name+'-input')
    config = output.with_name(output.name+'-docker-config')
    check(all(not path.exists() and not path.is_symlink() for path in (snapshot, config)),
          'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parents[1]
    contents, before = collect(root, module_root, strict_root, probe_root)
    output.mkdir(mode=0o700)
    name = 'prisena-dn-compile-'+uuid.uuid4().hex[:12]
    label = 'org.prisena.datanode.compile.owner'
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': str(output)}
    record = {'scope': 'finite original/owned/derivative compiler only; no class initialization/authentication/service',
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
    source_freeze = {'schema': 'prisena-hdfs-datanode-compile-source-freeze-v1',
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
        _, current = collect(root, module_root, strict_root, probe_root)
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
            _, after = collect(root, module_root, strict_root, probe_root)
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
    parent = {'schema': 'prisena-hdfs-datanode-compile-parent-audit-v1',
        'scope': 'actual host postchecks of finite compile only; not independent review or runtime acceptance',
        'passed': False, 'sourceFiles': {name: item['sha256'] for name, item in before.items()},
        'sourceFreezeSha256': sha(manifest_bytes), 'cohortSha256': sha(contents['compile/cohort.json']),
        'receiptsSha256': {}, 'receiverJar': None, 'failureIsFeatureRed': False}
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
        if compiler.get('receiverJar') is not None:
            jar_data, _ = read_input(output/'receiver.jar')
            check(sha(jar_data) == compiler['receiverJar']['sha256']
                  and len(jar_data) == compiler['receiverJar']['bytes'], 'actual receiver JAR differs from compiler receipt')
            parent['receiverJar'] = compiler['receiverJar']
    parent['passed'] = bool(record['passed'] and len(parent['receiptsSha256']) == 4 and parent['receiverJar']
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
