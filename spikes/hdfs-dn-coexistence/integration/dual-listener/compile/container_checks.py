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
    'server/datanode/DataXceiverServer', 'protocol/datatransfer/Receiver',
    'net/TcpPeerServer','server/datanode/ShortCircuitRegistry'))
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
    expected = set(cohort['repositoryInputs']) | {
        'compile/cohort.json','compile/run_checks.py','compile/container_checks.py',
        'compile/README.md','compile/warning-allowance.json'} | {
        'modules/'+name for name in cohort['moduleInputs']} | {'receiver/'+name for name in cohort['receiverInputs']}
    check(freeze['schema'] == 'prisena-hdfs-dual-listener-compile-source-freeze-v1'
          and freeze['image'] == cohort['image'] == IMAGE
          and set(freeze['files']) == expected and freeze['inputCount'] == len(expected),
          'exact explicit input snapshot required')
    actual = files(INPUT)
    check(set(actual) == expected | {'source-freeze.json'}
          and freeze['inputBytes'] == sum(x['bytes'] for x in freeze['files'].values())
          and freeze['inputBytes'] + path.stat().st_size <= 4194304, 'bounded exact source snapshot differs')
    for name,item in freeze['files'].items():
        relative = Path(name)
        check(not relative.is_absolute() and relative.as_posix() == name
              and all(part not in ('.','..') for part in relative.parts)
              and not name.startswith('normal/') and item['bytes'] <= 1048576 and actual[name] == item,
              'source input/hash/mode/size differs')
    for name,item in cohort['repositoryInputs'].items():
        check(actual[name] == {k:item[k] for k in ('sha256','bytes','mode')}, 'repository source identity differs')
    for prefix,entries in (('modules/',cohort['moduleInputs']),('receiver/',cohort['receiverInputs'])):
        for name,item in entries.items():
            check(actual[prefix+name] == item, 'producer input identity differs')
    contents = {name:(INPUT/name).read_bytes() for name in expected}
    validate_producers(contents,cohort)
    changes = json.loads(contents['source-changes.json'])
    check(len(changes['files']) == 6 and digest(contents['controlled-two-tcp.patch']) == changes['patch']['sha256'],
          'six-file actual derivative identity differs')
    for item in changes['files']:
        original = 'upstream/hadoop/'+item['repositoryPath']
        modified = 'derivative/'+item['repositoryPath']
        check(actual[original] == item['original'] and actual[modified] == item['modified'],
              'actual original/modified source bytes differ')
    return actual


def jar_entries(data):
    check(len(data) <= 1048576, 'bounded producer JAR required')
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        check(len(entries) <= 256 and len({x.filename for x in entries}) == len(entries)
              and all(x.file_size <= 1048576 for x in entries)
              and sum(x.file_size for x in entries) <= 8388608, 'bounded unique producer entries required')
        return {x.filename: digest(archive.read(x)) for x in entries if not x.is_dir()}


def validate_producers(contents, cohort):
    policy = json.loads(contents['compile/warning-allowance.json'])
    baseline = json.loads(contents['baseline/warning-allowance.json'])
    check(digest(contents['compile/warning-allowance.json']) == cohort['warningAllowanceSha256']
          and policy['warningCount'] == baseline['warningCount'] == 3
          and policy['automaticLearning'] is False and policy['lintSuppression'] is False
          and policy['baselinePolicySha256'] == digest(contents['baseline/warning-allowance.json'])
          and policy['originalStderr'] == baseline['allowedStderr']
          and digest(policy['originalStderr'].encode()) == policy['originalStderrSha256'],
          'exact original literal three-warning policy required')
    check(digest(contents[policy['originalSource']]) == policy['originalSourceSha256']
          and digest(contents[policy['modifiedSource']]) == policy['modifiedSourceSha256'],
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
          and digest(expected.encode()) == policy['modifiedStderrSha256'], 'static literal mapped diagnostic differs')
    parent = json.loads(contents['modules/parent-audit.json'])
    controller = json.loads(contents['modules/controller.json'])
    result = json.loads(contents['modules/result.json'])
    check(parent['passed'] is True and parent['phase'] == 'metadata-build'
          and all(parent[k] is True for k in ('sameClassesAndJarsAsRunA',
              'sourceToolsArtifactsClassesBeforeAfterStable','ownedDockerWaitRemoveExplicitAbsence',
              'metadataCaseCompiledButNotExecuted'))
          and parent['source14']['source-changes.json'] == digest(contents['modules/source-changes.json']),
          'actual reviewed module producer differs')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(parent['receiptsSha256'][name] == digest(contents['modules/'+name]), 'module receipt identity differs')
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
              and digest(data) == expected_jar['sha256'] and jar_entries(data) == expected_jar['entries'],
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
          and audit['sourceFreezeSha256'] == digest(contents['receiver/source-freeze.json'])
          and audit['cohortSha256'] == digest(contents['receiver/cohort.json'])
          and all(audit[k] is True for k in ('sourceBeforeAfterEqual','snapshotBeforeAfterEqual',
              'allOwnedCliChildrenWaited','privateDockerConfigRemoved','normalContainerExit',
              'ownedDockerWaitRemoveExplicitAbsence','sourceToolsJarsModulesBeforeAfterEqual',
              'allOwnedCompilerToolsWaited')), 'actual receiver producer postchecks differ')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(audit['receiptsSha256'][name] == digest(contents['receiver/'+name]), 'receiver receipt identity differs')
    source_map = {name: item['sha256'] for name,item in freeze['files'].items()}
    check(freeze['image'] == IMAGE and freeze['inputCount'] == len(source_map)
          and source_map == audit['sourceFiles']
          and source_map == {name:item['sha256'] for name,item in host['sourceBefore'].items()}
          and host['sourceBefore'] == host['sourceAfter']
          and contents['receiver/artifact-before.json'] == contents['receiver/artifact-after.json'],
          'receiver source/snapshot identities differ')
    check(source_map['compile/warning-allowance.json'] == digest(contents['baseline/warning-allowance.json'])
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
          and len(data) == expected_jar['bytes'] and digest(data) == expected_jar['sha256']
          and jar_entries(data) == expected_jar['entries'], 'full original receiver artifact differs')
    check(set(cohort['removedReceiverClasses']) == {
        'org/apache/hadoop/hdfs/server/datanode/DataXceiver.class',
        'org/apache/hadoop/hdfs/protocol/datatransfer/Receiver.class',
        'org/apache/hadoop/hdfs/protocol/datatransfer/Receiver$1.class'}
          and all(name in expected_jar['entries'] for name in cohort['removedReceiverClasses']),
          'exact controlled receiver dependency exclusion differs')


def inventory(cohort):
    check(sha(INPUT/'source-inventory.json') == cohort['sourceInventorySha256'], 'finite source index differs')
    source = frozen_inputs(cohort)
    compile_sources = cohort['originalSources']
    check(len(compile_sources) == len(set(compile_sources)) == 6
          and set(cohort['classPrefixes']) == set(PREFIXES)
          and set(compile_sources) == {x['path'] for x in cohort['originalSourceEntries']},
          'exact original six-source/control class set required')
    for item in cohort['originalSourceEntries']:
        path = INPUT/item['path']; data = path.read_bytes()
        check(sha(path) == item['sha256'] and len(data) == item['bytes']
              and item['mode'] == '0o644' and item['upstreamGitMode'] == '100644'
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original source/blob/mode differs')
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


record = {'schema':'prisena-hdfs-dual-listener-compile-result-v1',
    'scope':'six original/six actual derivative/two owned compiler only',
    'passed':False,'originalControlSucceeded':False,'lifecycleStrictCompilesSucceeded':False,
    'ownedStrictCompilesSucceeded':False,'derivativeCompiled':False,'twoIndependentOutputsEqual':False,
    'failureIsFeatureRed':False,'automaticWarningAllowance':False,'hadoopBootstrapExecuted':False,
    'classInitializationProbeExecuted':False,'authenticationExecuted':False,'credentialOperationExecuted':False,
    'dataNetworkTrafficExecuted':False,'servicesStarted':False,'shippingRuntimeSelected':False,
    'sourceVendorBinaryEquivalenceClaimed':False,'commands':commands}
before = None
try:
    cohort = json.loads((INPUT/'compile/cohort.json').read_bytes())
    policy = json.loads((INPUT/'compile/warning-allowance.json').read_bytes())
    Path('/tmp/receiver-compile-home').mkdir(mode=0o700)
    empty_source = WORK/'empty-source'; empty_source.mkdir()
    before = inventory(cohort); save('artifact-before.json',before)
    version = command('java-version',[str(JAVA/'java'),'-version'],10)
    check(version['exitCode'] == 0,'pinned Java version command refused')
    stock = set(before['stockClassNameReferenceNotBinaryEquivalence'])

    def within(name,prefixes):
        return name.endswith('.class') and any(name == p+'.class' or name.startswith(p+'$') for p in prefixes)

    def compile_java(label,sources,classpath,diagnostic,overlays=False):
        destination = WORK/label; destination.mkdir()
        args = [str(JAVA/'javac'),'-J-Xmx384m','-source','17','-target','17','--system','/opt/java/openjdk']
        if overlays:
            args += ['--add-modules','jdk.security.jgss']
            for module in ('java.security.jgss','jdk.security.jgss'):
                args += ['--patch-module',module+'=/input/modules/'+module+'-prototype.jar']
        args += ['-encoding','UTF-8','-g:source,lines','-proc:none','-implicit:none','-Xlint:all']
        if diagnostic == 'strict': args += ['-Werror']
        args += ['-Xmaxwarns','1000','-sourcepath',str(empty_source),'-classpath',':'.join(classpath),
                 '-d',str(destination),*[str(INPUT/name) for name in sources]]
        result = command(label+'-compile',args,70)
        raw = (WORK/(label+'-compile.stderr')).read_bytes()
        expected = b'' if diagnostic == 'strict' else policy[diagnostic+'Stderr'].encode()
        equal = raw == expected
        record.setdefault('diagnostics',{})[label] = {
            'strictWarningsDenied':diagnostic == 'strict','fullLiteralMatches':equal,
            'actualSha256':digest(raw),'expectedSha256':digest(expected),'automaticLearning':False}
        produced = files(destination)
        record['lastCompileStage'] = label; record['lastCompileExitCode'] = result['exitCode']
        record['lastCompileArtifacts'] = produced
        check(result['exitCode'] == 0 and result['stdoutBytes'] == 0 and equal,
              'exact source-bound compiler diagnostic refused; prerequisite failure, never feature RED')
        return produced

    controls = {}
    for label in ('original-a','original-b'):
        controls[label] = compile_java(label,cohort['originalSources'],before['classpath'],'original')
        check(set(controls[label]) == stock and all(within(x,PREFIXES) for x in controls[label]),
              'original six-source emitted set differs from exact stock JAR names')
    check(controls['original-a'] == controls['original-b'],'independent original class outputs differ')
    record['originalControlSucceeded'] = True; record['originalClasses'] = controls['original-a']
    lifecycle = {}
    for label in ('lifecycle-a','lifecycle-b'):
        lifecycle[label] = compile_java(label,[cohort['lifecycleSource']],[str(empty_source)],'strict')
        check(cohort['lifecycleClassPrefix']+'.class' in lifecycle[label]
              and all(within(x,[cohort['lifecycleClassPrefix']]) for x in lifecycle[label]),
              'real lifecycle output namespace differs')
    check(lifecycle['lifecycle-a'] == lifecycle['lifecycle-b'],'independent lifecycle outputs differ')
    record['lifecycleStrictCompilesSucceeded'] = True; record['lifecycleClasses'] = lifecycle['lifecycle-a']

    def package(label,directories,expected_entries,no_manifest=False):
        stage = WORK/(label+'-package'); stage.mkdir()
        for directory,entries in directories:
            for name,item in sorted(entries.items()):
                target = stage/name; target.parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(directory/name,target)
                check(sha(target) == item['sha256'],'staged real class differs')
        for name in ('LICENSE.txt','NOTICE.txt'):
            shutil.copyfile(INPUT/'upstream/hadoop'/name,stage/name)
        jar = WORK/(label+'.jar')
        args = [str(JAVA/'jar'),'--create','--file',str(jar),'--date=2026-10-28T00:00:00Z']
        if no_manifest: args += ['--no-manifest']
        args += ['-C',str(stage),'.']
        packed = command(label+'-package',args,20)
        check(packed['exitCode'] == 0 and packed['stdoutBytes'] == packed['stderrBytes'] == 0
              and jar.stat().st_size <= 1048576,'bounded actual JAR packaging refused')
        entries = jar_entries(jar.read_bytes())
        check(entries == expected_entries,'exact packaged production/legal entries differ')
        return {'sha256':sha(jar),'bytes':jar.stat().st_size,'entries':entries}

    full = cohort['receiverJar']['entries']
    remaining = {name:value for name,value in full.items() if name not in cohort['removedReceiverClasses']}
    receiver_packages = {}
    for label in ('receiver-only-a','receiver-only-b'):
        directory = WORK/(label+'-input'); directory.mkdir()
        with zipfile.ZipFile(INPUT/'receiver/receiver.jar') as archive:
            for name,expected in sorted(remaining.items()):
                relative = Path(name)
                check(not relative.is_absolute() and all(x not in ('.','..') for x in relative.parts),
                      'safe exact receiver entry required')
                target = directory/name; target.parent.mkdir(parents=True,exist_ok=True)
                target.write_bytes(archive.read(name));check(sha(target) == expected,'exact receiver extraction differs')
        extracted = files(directory)
        receiver_packages[label] = package(label,[(directory,extracted)],remaining,True)
    check(receiver_packages['receiver-only-a'] == receiver_packages['receiver-only-b'],
          'independent receiver-only packages differ')
    shutil.copyfile(WORK/'receiver-only-a.jar',WORK/'receiver-only.jar')
    receiver_only = receiver_packages['receiver-only-a']
    check(sha(WORK/'receiver-only.jar') == receiver_only['sha256'],'published receiver-only bytes differ')
    record['receiverOnlyJar'] = receiver_only

    joints = {}; derivative_only = {}; joint_owned = {}
    for letter in ('a','b'):
        label = 'joint-'+letter
        cp = [str(WORK/'receiver-only.jar'),str(WORK/('lifecycle-'+letter)),*before['classpath']]
        joints[label] = compile_java(label,[*cohort['derivativeSources'],*cohort['ownedSources']],cp,'modified',True)
        derived = {name:item for name,item in joints[label].items() if within(name,PREFIXES)}
        owned = {name:item for name,item in joints[label].items() if within(name,cohort['ownedClassPrefixes'])}
        check(set(derived) == stock and set(derived).isdisjoint(owned)
              and set(derived)|set(owned) == set(joints[label])
              and all(p+'.class' in owned for p in cohort['ownedClassPrefixes']),
              'real joint derivative/owned class namespace differs')
        for name in cohort['removedReceiverClasses']:
            check(derived[name]['sha256'] == full[name],'unchanged controlled DataXceiver/Receiver class differs')
        directory = WORK/('derivative-only-'+letter);directory.mkdir()
        for name,item in sorted(derived.items()):
            target = directory/name;target.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(WORK/label/name,target)
        check(files(directory) == derived,'filtered real derivative directory differs')
        derivative_only[letter] = derived; joint_owned[letter] = owned
    check(joints['joint-a'] == joints['joint-b'],'independent real joint class outputs differ')
    strict = {}
    for letter in ('a','b'):
        label = 'owned-'+letter
        cp = [str(WORK/('derivative-only-'+letter)),str(WORK/'receiver-only.jar'),
              str(WORK/('lifecycle-'+letter)),*before['classpath']]
        strict[letter] = compile_java(label,cohort['ownedSources'],cp,'strict',True)
        check(strict[letter] == joint_owned[letter],'strict owned output differs from real joint owned output')
    check(strict['a'] == strict['b'],'independent strict owned class outputs differ')
    record['ownedStrictCompilesSucceeded'] = True; record['strictOwnedEqualsJointOwned'] = True
    record['ownedClasses'] = strict['a']; record['derivativeClasses'] = derivative_only['a']
    record['derivativeCompiled'] = True; record['twoIndependentOutputsEqual'] = True

    legal = {name:sha(INPUT/'upstream/hadoop'/name) for name in ('LICENSE.txt','NOTICE.txt')}
    manifest = full['META-INF/MANIFEST.MF'];packages = {}
    for letter in ('a','b'):
        expected = dict(legal);expected['META-INF/MANIFEST.MF'] = manifest
        groups = [(WORK/('derivative-only-'+letter),derivative_only[letter]),
                  (WORK/('owned-'+letter),strict[letter]),(WORK/('lifecycle-'+letter),lifecycle['lifecycle-'+letter])]
        for _,group in groups:
            check(set(expected).isdisjoint(group),'duplicate production class namespace')
            expected.update({name:item['sha256'] for name,item in group.items()})
        classes = {name for name in expected if name.endswith('.class')}
        check(classes.isdisjoint(name for name in remaining if name.endswith('.class')),
              'receiver-only and dual-listener production FQNs overlap')
        packages[letter] = package('dual-listener-'+letter,groups,expected)
    check(packages['a'] == packages['b'],'independent final dual packages differ')
    shutil.copyfile(WORK/'dual-listener-a.jar',WORK/'dual-listener.jar')
    check(sha(WORK/'dual-listener.jar') == packages['a']['sha256'],'published dual package bytes differ')
    record['serverJars'] = {'receiver-only.jar':receiver_only,'dual-listener.jar':packages['a']}
    record['twoIndependentJarOutputsEqual'] = True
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
