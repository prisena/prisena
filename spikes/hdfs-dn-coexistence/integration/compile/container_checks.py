#!/usr/bin/env python3
"""Exact original/owned/derivative compilation only; never bootstrap or load a daemon."""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import zipfile

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
INPUT = Path('/input')
WORK = Path('/work')
OUTPUT = Path('/owned-output')
JAVA = Path('/opt/java/openjdk/bin')
PREFIXES = tuple('org/apache/hadoop/hdfs/' + name for name in (
    'server/datanode/DataNode', 'server/datanode/DataXceiver',
    'server/datanode/DataXceiverServer', 'protocol/datatransfer/Receiver'))
commands = []


def check(value, message):
    if not value:
        raise RuntimeError(message)


def sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for data in iter(lambda: stream.read(65536), b''):
            value.update(data)
    return value.hexdigest()


def save(name, value):
    data = (json.dumps(value, indent=2) + '\n').encode()
    check(len(data) <= 1048576, 'metadata receipt exceeds1MiB')
    (WORK/name).write_bytes(data)


def files(root):
    result = {}
    total = 0
    for path in sorted(root.rglob('*')):
        check(not path.is_symlink(), 'artifact symlink refused')
        if path.is_file():
            info = path.stat()
            total += info.st_size
            check(len(result) < 1024 and info.st_size <= 8388608 and total <= 62914560,
                  'bounded artifact file/count/spool ceiling')
            result[str(path.relative_to(root))] = {
                'sha256': sha(path), 'bytes': info.st_size,
                'mode': oct(stat.S_IMODE(info.st_mode))}
    return result


def selected_class(name):
    return name.endswith('.class') and any(
        name == prefix + '.class' or name.startswith(prefix + '$') for prefix in PREFIXES)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def frozen_inputs(cohort):
    path = INPUT/'source-freeze.json'
    check(path.stat().st_size <= 65536 and not path.is_symlink(), 'bounded source freeze required')
    freeze = json.loads(path.read_bytes())
    check(freeze['schema'] == 'prisena-hdfs-datanode-compile-source-freeze-v1'
          and freeze['image'] == cohort['image'], 'source freeze schema/image differs')
    expected = set(cohort['repositoryInputs']) | {
        'compile/cohort.json', 'compile/run_checks.py', 'compile/container_checks.py',
        'compile/README.md', 'compile/warning-allowance.json'} | {
        'modules/'+name for name in cohort['moduleInputs']} | {'strict/'+name for name in cohort['strictInputs']} | {
        'probe/'+name for name in cohort['originalProbeInputs']}
    check(set(freeze['files']) == expected and freeze['inputCount'] == len(expected),
          'exact explicit source freeze set differs')
    actual = files(INPUT)
    check(set(actual) == expected | {'source-freeze.json'}, 'snapshot has unexpected or missing file')
    check(freeze['inputBytes'] == sum(item['bytes'] for item in freeze['files'].values())
          and freeze['inputBytes'] + path.stat().st_size <= 4194304, 'input snapshot exceeds4MiB')
    for name, item in freeze['files'].items():
        relative = Path(name)
        check(not relative.is_absolute() and relative.as_posix() == name
              and all(part not in ('.', '..') for part in relative.parts)
              and item['bytes'] <= 1048576 and actual[name] == item,
              'snapshot file/hash/mode/size differs')
    for name, item in cohort['repositoryInputs'].items():
        check(actual[name] == {key: item[key] for key in ('sha256', 'bytes', 'mode')},
              'frozen repository input differs')
    for prefix, entries in (('modules/', cohort['moduleInputs']), ('strict/', cohort['strictInputs']),
                            ('probe/', cohort['originalProbeInputs'])):
        for name, item in entries.items():
            check(actual[prefix+name] == item, 'frozen producer input differs')
    contents = {name: (INPUT/name).read_bytes() for name in expected}
    validate_producers(contents, cohort)
    changes = json.loads(contents['derivative/source-changes.json'])
    check(changes['hadoopCommit'] == 'dbcc7cd797100e6b32cd84f85b53a5193a5f9af0'
          and len(changes['files']) == 2
          and digest(contents['derivative/controlled-read-dispatch.patch']) == changes['patchSha256'],
          'actual derivative source/patch identity differs')
    for item in changes['files']:
        original = 'upstream/hadoop/'+item['repositoryPath']
        modified = 'derivative/'+item['path']
        check(digest(contents[original]) == item['originalSha256']
              and len(contents[original]) == item['originalBytes']
              and digest(contents[modified]) == item['modifiedSha256']
              and len(contents[modified]) == item['modifiedBytes'] and item['mode'] == '0644',
              'actual derivative original/modified identity differs')
    return actual

def validate_producers(contents, cohort):
    allowance = json.loads(contents['compile/warning-allowance.json'])
    check(digest(contents['compile/warning-allowance.json']) == cohort['warningAllowanceSha256']
          and allowance['warningCount'] == 3 and allowance['initialStrictWarningCount'] == 2 and allowance['automaticLearning'] is False
          and allowance['lintSuppression'] is False, 'exact manual original diagnostic policy required')
    raw = contents['strict/control-a-compile.stderr']
    check(raw == allowance['strictStderr'].encode()
          and digest(raw) == allowance['strictStderrSha256']
          and raw.endswith(allowance['strictWerrorFooter'].encode())
          and allowance['initialAllowedStderr'].encode()
          == raw[:-len(allowance['strictWerrorFooter'].encode())] + b'2 warnings\n'
          and allowance['allowedStderr'].encode()
          == raw[:-len(allowance['strictWerrorFooter'].encode())]
              + allowance['lateFlowWarningBlock'].encode() + b'3 warnings\n'
          and digest(allowance['allowedStderr'].encode()) == allowance['allowedStderrSha256'],
          'strict raw prerequisite/manual warning blocks differ')
    check(digest(contents[allowance['source']]) == allowance['sourceSha256'],
          'warning-bearing original DataNode source differs')
    strict_host = json.loads(contents['strict/controller.json'])
    strict_result = json.loads(contents['strict/result.json'])
    check(strict_host['passed'] is False and strict_host['compilerPassed'] is False
          and strict_host['strictPristineControlObserved'] is False
          and strict_host['compilerResultSha256'] == digest(contents['strict/result.json'])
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
          and failed[0]['stderrSha256'] == digest(raw), 'strict original diagnostic command differs')
    inventory = json.loads(contents['source-inventory.json'])
    for item in inventory['files']:
        check(strict_host['sourceBefore'][item['path']]['sha256'] == item['sha256'],
              'strict prerequisite did not observe this original source')
    probe_raw = contents['probe/control-a-compile.stderr']
    check(probe_raw == allowance['allowedStderr'].encode()
          and digest(probe_raw) == allowance['originalProbeStderrSha256']
          and digest(allowance['initialAllowedStderr'].encode()) == allowance['initialAllowedStderrSha256'],
          'full manually selected original probe diagnostic differs')
    probe_host = json.loads(contents['probe/controller.json'])
    probe_result = json.loads(contents['probe/result.json'])
    check(probe_host['passed'] is False and probe_host['compilerPassed'] is False
          and probe_host['derivativeControlObserved'] is False and probe_host['failureIsFeatureRed'] is False
          and probe_host['compilerResultSha256'] == digest(contents['probe/result.json'])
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
          and probe_commands[0]['stdoutBytes'] == 0 and probe_commands[0]['stderrSha256'] == digest(probe_raw)
          and probe_diagnostic['strictWarningsDenied'] is False
          and probe_diagnostic['exactManualOriginalAllowance'] is True
          and probe_diagnostic['fullDiagnosticMatchesFrozenPolicy'] is False
          and probe_diagnostic['actualSha256'] == digest(probe_raw)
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
          and parent['source14']['source-changes.json'] == digest(contents['modules/source-changes.json'])
          and digest(contents['modules/source-changes.json']) == cohort['moduleSourceChangesSha256'],
          'reviewed module B parent/source identity differs')
    for name in ('controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'):
        check(parent['receiptsSha256'][name] == digest(contents['modules/'+name]),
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
              and digest(contents[name]) == expected['sha256'], 'paired module artifact identity differs')
        with zipfile.ZipFile(io.BytesIO(contents[name])) as archive:
            entries = archive.infolist()
            check(len(entries) <= 16 and len({entry.filename for entry in entries}) == len(entries)
                  and all(entry.file_size <= 1048576 for entry in entries), 'bounded exact module entries required')
            actual = {entry.filename: digest(archive.read(entry)) for entry in entries if not entry.is_dir()}
            check(actual == expected['entries'], 'paired module class/manifest entries differ')



def inventory(cohort):
    manifest_path = INPUT/'source-inventory.json'
    check(sha(manifest_path) == cohort['sourceInventorySha256'], 'source inventory identity differs')
    manifest = json.loads(manifest_path.read_text())
    check(manifest['fileCount'] == len(manifest['files']) == 30
          and manifest['upstreamPatch'] is None, 'exact original source inventory required')
    source = frozen_inputs(cohort)
    check(sum(item['bytes'] for item in source.values()) <= 4194304, 'input exceeds4MiB')
    for item in manifest['files']:
        path = INPUT/item['path']
        data = path.read_bytes()
        check(item['upstreamGitMode'] == '100644' and item['mode'] == '0o644'
              and stat.S_IMODE(path.stat().st_mode) == 0o644
              and len(data) == item['bytes'] and sha(path) == item['sha256']
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original source/blob/mode differs')
    compile_sources = manifest['pristineCompileSources']
    check(compile_sources == cohort['originalSources'], 'original source order differs')
    check(len(compile_sources) == 4 and len(set(compile_sources)) == 4
          and {Path(name).name for name in compile_sources}
          == {'DataNode.java', 'DataXceiver.java', 'DataXceiverServer.java', 'Receiver.java'},
          'exact four original compilation inputs required')
    tools = {}
    for name, expected in cohort['toolsSha256'].items():
        check(sha(Path(name)) == expected, 'pinned JDK compiler tool differs')
        tools[name] = expected
    check(sha(Path('/opt/java/openjdk/lib/modules')) == cohort['javaModulesSha256']
          and sha(Path('/opt/java/openjdk/release')) == cohort['javaReleaseSha256'],
          'installed module/release identity differs')
    classpath = cohort['classpath']
    check(len(classpath) == len(set(classpath)) == 328
          and set(classpath) == set(cohort['jarsSha256']), 'exact ordered328-JAR cohort required')
    jars, legal_entries, stock_classes = {}, {}, {}
    for name in classpath:
        path = Path(name)
        check(path.is_absolute() and path.is_file() and path.suffix == '.jar'
              and str(path).startswith('/opt/hadoop/share/hadoop/')
              and not any(char in name for char in ':*\n\r'), 'explicit JAR-only classpath required')
        check(sha(path) == cohort['jarsSha256'][name], 'pinned classpath JAR differs')
        jars[name] = cohort['jarsSha256'][name]
        with zipfile.ZipFile(path) as archive:
            entries = archive.infolist()
            check(len(entries) <= 65536 and len({entry.filename for entry in entries}) == len(entries),
                  'JAR entry count/uniqueness ceiling')
            notices = {}
            for entry in entries:
                if entry.is_dir():
                    continue
                if selected_class(entry.filename):
                    check(entry.filename not in stock_classes and entry.file_size <= 1048576,
                          'ambiguous or oversized stock class resource')
                    stock_classes[entry.filename] = {
                        'jar': name, 'bytes': entry.file_size,
                        'sha256': hashlib.sha256(archive.read(entry)).hexdigest()}
                if any(word in entry.filename.upper().split('/')[-1]
                       for word in ('LICENSE', 'NOTICE', 'COPYING')):
                    check(entry.file_size <= 2097152, 'bounded JAR legal entry required')
                    notices[entry.filename] = {'bytes': entry.file_size,
                        'sha256': hashlib.sha256(archive.read(entry)).hexdigest()}
            legal_entries[name] = notices
    check(set(cohort['originalProbeStockClassNames']) == set(stock_classes),
          'frozen complete-original probe names differ from pinned stock JAR classes')
    check(all(prefix+'.class' in stock_classes for prefix in PREFIXES),
          'original top-level class resources absent')
    legal = {}
    for base in (Path('/opt/hadoop'), Path('/opt/java/openjdk/legal')):
        candidates = (list(base.rglob('*')) if base.name == 'legal' else
                      [*base.glob('LICENSE*'), *base.glob('NOTICE*'), *base.glob('licenses/*')])
        for path in sorted(candidates):
            if path.is_file():
                legal[str(path)] = {'sha256': sha(path), 'bytes': path.stat().st_size,
                    'mode': oct(stat.S_IMODE(path.lstat().st_mode)),
                    'symlink': os.readlink(path) if path.is_symlink() else None}
    for name in ('LICENSE.txt', 'NOTICE.txt'):
        check(sha(INPUT/'upstream/hadoop'/name) == sha(Path('/opt/hadoop')/name),
              'original Hadoop legal input differs from exact image')
    return {'sourceFiles': source, 'compileSources': compile_sources, 'toolsSha256': tools,
        'javaModulesSha256': cohort['javaModulesSha256'], 'javaReleaseSha256': cohort['javaReleaseSha256'],
        'classpath': classpath, 'jarsSha256': jars, 'jarLegalEntries': legal_entries,
        'moduleJars': cohort['moduleJars'], 'sourceFreezeSha256': sha(INPUT/'source-freeze.json'),
        'distributionLegalFiles': legal, 'stockClassNameReferenceNotBinaryEquivalence': stock_classes}


def command(label, arguments, seconds):
    fact = {'label': label, 'arguments': arguments, 'started': False,
            'actualWaitReturned': False, 'timedOut': False, 'killSent': False}
    commands.append(fact)
    process = None
    stdout = WORK/(label+'.stdout')
    stderr = WORK/(label+'.stderr')
    try:
        with stdout.open('xb') as out, stderr.open('xb') as err:
            process = subprocess.Popen(arguments, stdin=subprocess.DEVNULL, stdout=out, stderr=err,
                cwd=WORK, env={'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': '/tmp/receiver-compile-home'})
            fact.update(started=True, pid=process.pid)
            try:
                fact['exitCode'] = process.wait(timeout=seconds)
                fact['actualWaitReturned'] = True
            except subprocess.TimeoutExpired:
                fact['timedOut'] = True
                raise RuntimeError('owned compiler-tool deadline exceeded')
    finally:
        if process is not None:
            try:
                if process.poll() is None:
                    fact['killSent'] = True
                    process.kill()
            finally:
                fact['exitCode'] = process.wait(timeout=5)
                fact['actualWaitReturned'] = True
        for key, path in (('stdout', stdout), ('stderr', stderr)):
            if path.is_file():
                check(path.stat().st_size <= 1048576, 'raw compiler diagnostic exceeds1MiB')
                fact[key+'Bytes'] = path.stat().st_size
                fact[key+'Sha256'] = sha(path)
    return fact


record = {'schema': 'prisena-hdfs-datanode-compile-result-v1',
    'scope': 'exact original/owned/derivative compiler only',
    'passed': False, 'originalControlSucceeded': False, 'ownedStrictCompilesSucceeded': False,
    'derivativeCompiled': False, 'upstreamWarningExceptionApplied': False,
    'automaticWarningAllowance': False, 'failureIsFeatureRed': False,
    'hadoopBootstrapExecuted': False, 'classInitializationProbeExecuted': False,
    'authenticationExecuted': False, 'credentialOperationExecuted': False,
    'dataNetworkTrafficExecuted': False, 'servicesStarted': False,
    'sourceVendorBinaryEquivalenceClaimed': False, 'shippingRuntimeSelected': False,
    'commands': commands}
before = None
try:
    cohort = json.loads((INPUT/'compile/cohort.json').read_bytes())
    allowance = json.loads((INPUT/'compile/warning-allowance.json').read_bytes())
    Path('/tmp/receiver-compile-home').mkdir(mode=0o700)
    empty_source = WORK/'empty-source'
    empty_source.mkdir()
    before = inventory(cohort)
    save('artifact-before.json', before)
    version = command('java-version', [str(JAVA/'java'), '-version'], 10)
    check(version['exitCode'] == 0, 'exact Java version command failed')
    expected_classes = set(before['stockClassNameReferenceNotBinaryEquivalence'])

    def compile_java(label, sources, classpath, strict, enum_overlay=False):
        destination = WORK/label
        destination.mkdir()
        arguments = [str(JAVA/'javac'), '-J-Xmx384m']
        if enum_overlay:
            arguments += ['-source', '17', '-target', '17', '--system', '/opt/java/openjdk',
                '--add-modules', 'jdk.security.jgss', '--patch-module',
                'jdk.security.jgss=/input/modules/jdk.security.jgss-prototype.jar']
        else:
            arguments += ['--release', '17']
        arguments += ['-encoding', 'UTF-8', '-g:source,lines', '-proc:none', '-implicit:none', '-Xlint:all']
        if strict:
            arguments += ['-Werror']
        arguments += ['-Xmaxwarns', '1000', '-sourcepath', str(empty_source),
            '-classpath', ':'.join(classpath), '-d', str(destination), *[str(INPUT/name) for name in sources]]
        result = command(label+'-compile', arguments, 70)
        diagnostic = (WORK/(label+'-compile.stderr')).read_bytes()
        exact = diagnostic == (b'' if strict else allowance['allowedStderr'].encode())
        record.setdefault('diagnostics', {})[label] = {
            'strictWarningsDenied': strict, 'exactManualOriginalAllowance': not strict,
            'fullDiagnosticMatchesFrozenPolicy': exact,
            'actualSha256': result['stderrSha256'],
            'expectedSha256': digest(b'') if strict else allowance['allowedStderrSha256']}
        produced = files(destination)
        record['lastCompileArtifacts'] = produced
        record['lastCompileExitCode'] = result['exitCode']
        check(result['exitCode'] == 0 and result['stdoutBytes'] == 0 and exact,
              'exact compiler diagnostic policy refused; prerequisite failure, never feature RED')
        return produced

    controls = {}
    for label in ('control-a', 'control-b'):
        produced = compile_java(label, cohort['originalSources'], before['classpath'], False)
        check(set(produced) == expected_classes and all(selected_class(name) for name in produced),
              'original emitted class set differs from pinned stock name inventory')
        controls[label] = produced
    check(controls['control-a'] == controls['control-b'], 'two original controls differ')
    record['originalControlSucceeded'] = True
    record['originalControls'] = controls
    record['upstreamWarningExceptionApplied'] = True
    owned = {}
    owned_prefixes = cohort['ownedClassPrefixes']
    check(len(cohort['ownedSources']) == len(set(cohort['ownedSources'])) == len(owned_prefixes) == 8,
          'exact eight owned compilation inputs required')
    for label in ('owned-a', 'owned-b'):
        produced = compile_java(label, cohort['ownedSources'], before['classpath'], True, True)
        check(all(prefix+'.class' in produced for prefix in owned_prefixes)
              and all(name.endswith('.class') and any(name == prefix+'.class' or name.startswith(prefix+'$')
                  for prefix in owned_prefixes) for name in produced), 'owned class output set differs')
        owned[label] = produced
    check(owned['owned-a'] == owned['owned-b'], 'two strict owned compiles differ')
    record['ownedStrictCompilesSucceeded'] = True
    record['ownedClasses'] = owned['owned-a']
    derivatives = {}
    for label in ('derivative-a', 'derivative-b'):
        produced = compile_java(label, cohort['derivativeSources'],
            [str(WORK/'owned-a'), *before['classpath']], False)
        check(set(produced) == expected_classes and all(selected_class(name) for name in produced),
              'derivative emitted class set differs from original control')
        derivatives[label] = produced
    check(derivatives['derivative-a'] == derivatives['derivative-b'], 'two derivative compiles differ')
    unchanged_prefixes = (PREFIXES[0], PREFIXES[2])
    unchanged = {name: item for name, item in controls['control-a'].items()
        if any(name == prefix+'.class' or name.startswith(prefix+'$') for prefix in unchanged_prefixes)}
    check(unchanged and all(derivatives['derivative-a'][name] == item for name, item in unchanged.items()),
          'unchanged DataNode/DataXceiverServer classes differ from original control')
    check(all(derivatives['derivative-a'][prefix+'.class'] != controls['control-a'][prefix+'.class']
              for prefix in (PREFIXES[1], PREFIXES[3])), 'actual modified dispatch classes did not change')
    record['derivativeCompiled'] = True
    record['derivativeClasses'] = derivatives['derivative-a']
    record['unchangedOriginalClasses'] = unchanged
    record['twoIndependentOutputsEqual'] = True
    stage = WORK/'receiver-package'
    stage.mkdir()
    expected_entries = {name: item['sha256'] for name, item in owned['owned-a'].items()}
    derivative_selected = {name: item for name, item in derivatives['derivative-a'].items()
        if any(name == prefix+'.class' or name.startswith(prefix+'$') for prefix in (PREFIXES[1], PREFIXES[3]))}
    for directory, entries in ((WORK/'owned-a', owned['owned-a']), (WORK/'derivative-a', derivative_selected)):
        for name, item in sorted(entries.items()):
            target = stage/name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(directory/name, target)
            check(sha(target) == item['sha256'], 'staged receiver class differs')
            expected_entries[name] = item['sha256']
    for name in ('LICENSE.txt', 'NOTICE.txt'):
        target = stage/name
        shutil.copyfile(INPUT/'upstream/hadoop'/name, target)
        expected_entries[name] = sha(target)
    jar = WORK/'receiver.jar'
    packed = command('package-receiver', [str(JAVA/'jar'), '--create', '--file', str(jar),
        '--date=2026-10-27T00:00:00Z', '-C', str(stage), '.'], 20)
    check(packed['exitCode'] == 0 and packed['stdoutBytes'] == packed['stderrBytes'] == 0
          and jar.stat().st_size <= 1048576, 'bounded receiver JAR packaging refused')
    with zipfile.ZipFile(jar) as archive:
        infos = archive.infolist()
        check(len(infos) <= 256 and len({entry.filename for entry in infos}) == len(infos)
              and all(entry.file_size <= 1048576 for entry in infos), 'bounded unique receiver JAR entries required')
        entries = {entry.filename: digest(archive.read(entry)) for entry in infos if not entry.is_dir()}
    check(set(entries) == set(expected_entries) | {'META-INF/MANIFEST.MF'}
          and all(entries[name] == value for name, value in expected_entries.items())
          and entries['META-INF/MANIFEST.MF']
              == cohort['moduleJars']['jdk.security.jgss']['entries']['META-INF/MANIFEST.MF'],
          'receiver JAR exact class/legal/manifest entries differ')
    record['receiverJar'] = {'sha256': sha(jar), 'bytes': jar.stat().st_size, 'entries': entries}
    record['passed'] = True
except BaseException as error:
    record['failureType'] = type(error).__name__
    record['failure'] = str(error)
    record['passed'] = False
finally:
    try:
        after = inventory(json.loads((INPUT/'compile/cohort.json').read_text()))
        save('artifact-after.json', after)
        record['sourceToolsJarsModulesBeforeAfterEqual'] = before is not None and before == after
        if not record['sourceToolsJarsModulesBeforeAfterEqual']:
            record['passed'] = False
    except BaseException as error:
        record['afterInventoryFailure'] = type(error).__name__ + ': ' + str(error)
        record['passed'] = False
    record['allOwnedCompilerToolsWaited'] = all(
        not item['started'] or item['actualWaitReturned'] for item in commands)
    if not record['allOwnedCompilerToolsWaited'] or any(item['killSent'] for item in commands):
        record['passed'] = False
    try:
        output = files(WORK)
        for name in output:
            target = OUTPUT/name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(WORK/name, target)
        check(all(sha(OUTPUT/name) == item['sha256'] for name, item in output.items()),
              'copied compiler output identity differs')
        record['spoolBytes'] = sum(item['bytes'] for item in output.values())
        record['spoolArtifacts'] = output
        record['copiedOutputBytesVerified'] = True
    except BaseException as error:
        record['outputCopyFailure'] = type(error).__name__ + ': ' + str(error)
        record['passed'] = False
    data = (json.dumps(record, indent=2)+'\n').encode()
    check(len(data) <= 1048576, 'result receipt exceeds1MiB')
    (OUTPUT/'result.json').write_bytes(data)
print(json.dumps({'passed': record['passed'], 'derivativeCompiled': record['derivativeCompiled'],
                  'failure': record.get('failure'), 'failureIsFeatureRed': False}))
sys.exit(0 if record['passed'] else 1)
